use std::sync::Arc;

use tokio::sync::{mpsc, watch};

use crate::worker::WorkerCommand;
use crate::{MediaSessionState, MediaSmtcError, SessionFilterConfig};

/// Safe facade over Windows SMTC session monitoring and transport controls.
pub trait MediaController: Send + Sync {
    /// Returns the latest observed SMTC session state.
    fn state(&self) -> MediaSessionState;

    /// Toggles playback between playing and paused on the bound session.
    fn play_pause(&self) -> Result<(), MediaSmtcError>;

    /// Skips to the next track on the bound session.
    fn next(&self) -> Result<(), MediaSmtcError>;

    /// Returns to the previous track on the bound session.
    fn prev(&self) -> Result<(), MediaSmtcError>;
}

struct WorkerShutdownGuard {
    cmd_tx: mpsc::UnboundedSender<WorkerCommand>,
}

impl Drop for WorkerShutdownGuard {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(WorkerCommand::Shutdown);
    }
}

/// Live Windows SMTC controller backed by a dedicated WinRT MTA worker thread.
#[derive(Clone)]
pub struct SmtcController {
    state_rx: watch::Receiver<MediaSessionState>,
    cmd_tx: mpsc::UnboundedSender<WorkerCommand>,
    _shutdown: Arc<WorkerShutdownGuard>,
}

impl SmtcController {
    pub(crate) fn new(
        state_rx: watch::Receiver<MediaSessionState>,
        cmd_tx: mpsc::UnboundedSender<WorkerCommand>,
    ) -> Self {
        let shutdown = Arc::new(WorkerShutdownGuard {
            cmd_tx: cmd_tx.clone(),
        });
        Self {
            state_rx,
            cmd_tx,
            _shutdown: shutdown,
        }
    }

    /// Returns a watch receiver notified whenever the active SMTC snapshot changes.
    pub fn subscribe(&self) -> watch::Receiver<MediaSessionState> {
        self.state_rx.clone()
    }

    /// Updates the session filtering policy on the running SMTC worker.
    pub fn set_filter_config(&self, filter: SessionFilterConfig) -> Result<(), MediaSmtcError> {
        self.cmd_tx
            .send(WorkerCommand::UpdateFilter(filter))
            .map_err(|_| MediaSmtcError::WorkerDisconnected)
    }

    /// Pauses or resumes SMTC session observation and thumbnail fetching.
    pub fn set_paused(&self, paused: bool) -> Result<(), MediaSmtcError> {
        self.cmd_tx
            .send(WorkerCommand::SetPaused(paused))
            .map_err(|_| MediaSmtcError::WorkerDisconnected)
    }

    fn send_transport(&self, command: WorkerCommand) -> Result<(), MediaSmtcError> {
        if !self.state_rx.borrow().is_active() {
            return Err(MediaSmtcError::NoActiveSession);
        }
        self.cmd_tx
            .send(command)
            .map_err(|_| MediaSmtcError::WorkerDisconnected)
    }
}

impl MediaController for SmtcController {
    fn state(&self) -> MediaSessionState {
        self.state_rx.borrow().clone()
    }

    fn play_pause(&self) -> Result<(), MediaSmtcError> {
        self.send_transport(WorkerCommand::PlayPause)
    }

    fn next(&self) -> Result<(), MediaSmtcError> {
        self.send_transport(WorkerCommand::Next)
    }

    fn prev(&self) -> Result<(), MediaSmtcError> {
        self.send_transport(WorkerCommand::Previous)
    }
}
