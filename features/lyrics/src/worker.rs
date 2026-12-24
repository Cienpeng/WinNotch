use std::sync::Arc;
use std::thread::{self, JoinHandle};

use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle as TokioJoinHandle;

use crate::{LyricEngine, LyricsError, SyncedLyrics, TrackQuery};

/// Asynchronous lyric lookup state observed by the notch UI.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum TrackLyricsState {
    #[default]
    Idle,
    Loading {
        fingerprint: String,
    },
    Ready {
        fingerprint: String,
        lyrics: Arc<SyncedLyrics>,
    },
    Unavailable {
        fingerprint: String,
    },
}

enum WorkerCommand {
    Request {
        fingerprint: String,
        query: TrackQuery,
    },
    Clear,
    ClearCache(oneshot::Sender<Result<usize, LyricsError>>),
    Shutdown,
}

struct WorkerShutdownGuard {
    tx: mpsc::UnboundedSender<WorkerCommand>,
    join_handle: Option<JoinHandle<()>>,
}

impl Drop for WorkerShutdownGuard {
    fn drop(&mut self) {
        let _ = self.tx.send(WorkerCommand::Shutdown);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

/// Cloneable handle to the background Tokio lyric lookup service.
#[derive(Clone)]
pub struct LyricController {
    cmd_tx: mpsc::UnboundedSender<WorkerCommand>,
    state_rx: watch::Receiver<TrackLyricsState>,
    _shutdown: Arc<WorkerShutdownGuard>,
}

impl LyricController {
    /// Queues a non-blocking lyric lookup, cancelling any stale in-flight request.
    pub fn request_track(&self, fingerprint: impl Into<String>, query: TrackQuery) {
        let _ = self.cmd_tx.send(WorkerCommand::Request {
            fingerprint: fingerprint.into(),
            query,
        });
    }

    /// Clears active lyric state when playback stops and no SMTC session remains.
    pub fn clear(&self) {
        let _ = self.cmd_tx.send(WorkerCommand::Clear);
    }

    /// Clears persisted SQLite lyrics cache through the worker's single connection.
    pub fn clear_cache(&self) -> oneshot::Receiver<Result<usize, LyricsError>> {
        let (tx, rx) = oneshot::channel();
        if let Err(err) = self.cmd_tx.send(WorkerCommand::ClearCache(tx))
            && let WorkerCommand::ClearCache(reply) = err.0
        {
            let _ = reply.send(Err(LyricsError::CacheFailed(
                "lyric worker disconnected".to_owned(),
            )));
        }
        rx
    }

    /// Returns the latest [`TrackLyricsState`] snapshot.
    pub fn state(&self) -> TrackLyricsState {
        self.state_rx.borrow().clone()
    }

    /// Returns a cloned watch receiver for async UI updates.
    pub fn subscribe(&self) -> watch::Receiver<TrackLyricsState> {
        self.state_rx.clone()
    }
}

/// Spawns the dedicated background Tokio lyric worker thread.
pub fn start_lyric_service() -> Result<LyricController, LyricsError> {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (state_tx, state_rx) = watch::channel(TrackLyricsState::Idle);

    let join_handle = thread::Builder::new()
        .name("winnotch-lyrics".to_owned())
        .spawn(move || run_worker_thread(cmd_rx, state_tx))
        .map_err(|err| LyricsError::ProviderFailed(err.to_string()))?;

    let shutdown = Arc::new(WorkerShutdownGuard {
        tx: cmd_tx.clone(),
        join_handle: Some(join_handle),
    });
    Ok(LyricController {
        cmd_tx,
        state_rx,
        _shutdown: shutdown,
    })
}

fn run_worker_thread(
    mut cmd_rx: mpsc::UnboundedReceiver<WorkerCommand>,
    state_tx: watch::Sender<TrackLyricsState>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            tracing::error!(?err, "failed to create lyric Tokio runtime");
            return;
        }
    };

    runtime.block_on(async move {
        let engine = Arc::new(LyricEngine::with_default_providers());
        let (done_tx, mut done_rx) =
            mpsc::unbounded_channel::<(u64, String, Option<SyncedLyrics>)>();
        let mut generation: u64 = 0;
        let mut in_flight: Option<TokioJoinHandle<()>> = None;

        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => match cmd {
                    Some(WorkerCommand::Request { fingerprint, query }) => {
                        generation = generation.wrapping_add(1);
                        if let Some(handle) = in_flight.take() {
                            handle.abort();
                        }
                        if query.title.trim().is_empty() {
                            let _ = state_tx.send(TrackLyricsState::Unavailable { fingerprint });
                            continue;
                        }
                        let _ = state_tx.send(TrackLyricsState::Loading {
                            fingerprint: fingerprint.clone(),
                        });
                        let current_gen = generation;
                        let eng = engine.clone();
                        let tx = done_tx.clone();
                        in_flight = Some(tokio::spawn(async move {
                            let resolved = eng.resolve(&query).await;
                            let _ = tx.send((current_gen, fingerprint, resolved));
                        }));
                    }
                    Some(WorkerCommand::Clear) => {
                        generation = generation.wrapping_add(1);
                        if let Some(handle) = in_flight.take() {
                            handle.abort();
                        }
                        let _ = state_tx.send(TrackLyricsState::Idle);
                    }
                    Some(WorkerCommand::ClearCache(reply)) => {
                        let res = engine.clear_cache();
                        let _ = reply.send(res);
                    }
                    Some(WorkerCommand::Shutdown) | None => {
                        if let Some(handle) = in_flight.take() {
                            handle.abort();
                        }
                        break;
                    }
                },
                Some((res_gen, fingerprint, resolved)) = done_rx.recv() => {
                    if res_gen != generation {
                        continue;
                    }
                    in_flight = None;
                    let next_state = match resolved {
                        Some(lyrics) => {
                            tracing::debug!(
                                fingerprint = %fingerprint,
                                source = %lyrics.source,
                                lines = lyrics.lines.len(),
                                has_translation = lyrics.has_translation(),
                                "[lyrics] dispatch to UI (Ready)"
                            );
                            TrackLyricsState::Ready {
                                fingerprint,
                                lyrics: Arc::new(lyrics),
                            }
                        }
                        None => {
                            tracing::debug!(
                                fingerprint = %fingerprint,
                                lines = 0,
                                "[lyrics] dispatch to UI (Unavailable)"
                            );
                            TrackLyricsState::Unavailable { fingerprint }
                        }
                    };
                    let _ = state_tx.send(next_state);
                }
            }
        }
    });
}
