use std::sync::mpsc as std_mpsc;

use tokio::sync::{mpsc, watch};

use crate::{MediaSessionState, MediaSmtcError, SessionFilterConfig};

/// Commands sent from `SmtcController` to the dedicated WinRT SMTC worker thread.
#[derive(Debug, Clone)]
pub(crate) enum WorkerCommand {
    PlayPause,
    Next,
    Previous,
    UpdateFilter(SessionFilterConfig),
    SetPaused(bool),
    Shutdown,
}

/// Spawns the dedicated WinRT MTA background thread monitoring Windows SMTC sessions.
pub(crate) fn spawn_worker(
    filter: SessionFilterConfig,
) -> Result<
    (
        watch::Receiver<MediaSessionState>,
        mpsc::UnboundedSender<WorkerCommand>,
    ),
    MediaSmtcError,
> {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = filter;
        Err(MediaSmtcError::UnsupportedPlatform)
    }

    #[cfg(target_os = "windows")]
    {
        win_impl::spawn_worker_windows(filter)
    }
}

#[cfg(target_os = "windows")]
mod win_impl {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use tokio::sync::{mpsc, watch};
    use tokio::task::LocalSet;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as SmtcManager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as SmtcMediaProperties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as SmtcPlaybackStatus,
    };

    use super::{WorkerCommand, std_mpsc};
    use crate::com_guards::{BoundSession, ComMtaGuard, ManagerGuard, WorkerEvent};
    use crate::session_picker::{self, SessionCandidate};
    use crate::thumbnail::{self, ThumbnailCache};
    use crate::timeline::{
        adjust_baseline_for_filetime, current_windows_filetime_100ns, sanitize_playback_rate,
        ticks_100ns_to_ms,
    };
    use crate::transport::dispatch_transport_command;
    use crate::{
        MediaSessionState, MediaSmtcError, MediaSnapshot, PlaybackStatus, SessionFilterConfig,
    };

    const WORKER_THREAD_NAME: &str = "winnotch-smtc";
    const SMTC_STARTUP_TIMEOUT: Duration = Duration::from_secs(5);
    const SMTC_IPC_TIMEOUT: Duration = Duration::from_secs(3);
    const THUMBNAIL_TASK_TIMEOUT: Duration = Duration::from_secs(6);
    const PLAYING_SEEK_PUBLISH_THRESHOLD_MS: u64 = 500;

    struct ThumbResult {
        generation: u64,
        fingerprint: String,
        bytes: Option<Arc<[u8]>>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum ReselectOutcome {
        KeptSame,
        Switched,
        Cleared,
    }

    struct SmtcWorkerState {
        filter: SessionFilterConfig,
        state_tx: watch::Sender<MediaSessionState>,
        event_tx: mpsc::UnboundedSender<WorkerEvent>,
        thumb_tx: mpsc::UnboundedSender<ThumbResult>,
        bound: Option<BoundSession>,
        current_snapshot: Option<MediaSnapshot>,
        thumb_cache: ThumbnailCache,
        generation: u64,
    }

    impl SmtcWorkerState {
        fn new(
            filter: SessionFilterConfig,
            state_tx: watch::Sender<MediaSessionState>,
            event_tx: mpsc::UnboundedSender<WorkerEvent>,
            thumb_tx: mpsc::UnboundedSender<ThumbResult>,
        ) -> Self {
            Self {
                filter,
                state_tx,
                event_tx,
                thumb_tx,
                bound: None,
                current_snapshot: None,
                thumb_cache: ThumbnailCache::new(),
                generation: 0,
            }
        }

        fn publish_current(&self) {
            let next = match &self.current_snapshot {
                Some(snap) => MediaSessionState::Active(snap.clone()),
                None => MediaSessionState::NoSession,
            };
            self.state_tx.send_if_modified(|cur| {
                if !should_publish_change(cur, &next) {
                    false
                } else {
                    *cur = next;
                    true
                }
            });
        }

        fn clear_bound_session(&mut self, reason: &'static str) {
            let had_active = self.bound.is_some() || self.current_snapshot.is_some();
            if let Some(mut old) = self.bound.take() {
                old.unbind();
            }
            self.thumb_cache.clear();
            self.current_snapshot = None;
            if had_active {
                tracing::debug!(
                    reason,
                    "[smtc-worker] transitioning session state to NoSession"
                );
            }
            self.publish_current();
        }

        async fn reselect_and_sync(&mut self, manager: &SmtcManager) -> ReselectOutcome {
            let raw_sessions = match manager.GetSessions() {
                Ok(vec_view) => {
                    let count = vec_view.Size().unwrap_or(0);
                    let mut list = Vec::with_capacity(count as usize);
                    for i in 0..count {
                        if let Ok(sess) = vec_view.GetAt(i) {
                            list.push(sess);
                        }
                    }
                    list
                }
                Err(err) => {
                    tracing::warn!(?err, "SMTC GetSessions failed");
                    Vec::new()
                }
            };

            let system_current = manager.GetCurrentSession().ok();
            let mut candidates = Vec::with_capacity(raw_sessions.len());
            for (index, sess) in raw_sessions.iter().enumerate() {
                let app_id = sess
                    .SourceAppUserModelId()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let raw_status = sess
                    .GetPlaybackInfo()
                    .ok()
                    .and_then(|info| info.PlaybackStatus().ok());
                let is_playing = raw_status == Some(SmtcPlaybackStatus::Playing);
                let is_closed = raw_status == Some(SmtcPlaybackStatus::Closed);
                let is_current = system_current.as_ref().is_some_and(|cur| cur == sess);
                candidates.push(
                    SessionCandidate::new(index, app_id)
                        .with_playing(is_playing)
                        .with_system_current(is_current)
                        .with_closed(is_closed),
                );
            }

            let prev_app_id = self.bound.as_ref().map(|b| b.source_app_id.as_str());
            let Some(best_idx) =
                session_picker::pick_best_session(&candidates, &self.filter, prev_app_id)
            else {
                self.clear_bound_session("no eligible SMTC sessions remain");
                return ReselectOutcome::Cleared;
            };

            let picked_session = raw_sessions[best_idx].clone();
            let picked_app_id = candidates[best_idx].source_app_id().to_owned();

            if self
                .bound
                .as_ref()
                .is_some_and(|b| b.session == picked_session)
            {
                return ReselectOutcome::KeptSame;
            }

            // Unbind old session events strictly before subscribing to the new target session.
            if let Some(mut old) = self.bound.take() {
                old.unbind();
            }
            self.thumb_cache.clear();
            self.current_snapshot = None;
            self.generation = self.generation.wrapping_add(1);
            let gen_id = self.generation;

            match BoundSession::bind(
                gen_id,
                picked_app_id.clone(),
                picked_session,
                &self.event_tx,
            ) {
                Ok(bound) => {
                    tracing::debug!(
                        source_app_id = %picked_app_id,
                        generation = gen_id,
                        "bound SMTC media session"
                    );
                    self.bound = Some(bound);
                    self.refresh_all_for_bound(manager).await;
                    ReselectOutcome::Switched
                }
                Err(err) => {
                    tracing::warn!(
                        ?err,
                        source_app_id = %picked_app_id,
                        "failed to subscribe SMTC session events"
                    );
                    self.clear_bound_session("failed to subscribe SMTC session events");
                    ReselectOutcome::Cleared
                }
            }
        }

        async fn refresh_all_for_bound(&mut self, manager: &SmtcManager) {
            let _ = self.refresh_media_properties(false).await;
            if !self.refresh_playback_and_timeline() {
                let _ = Box::pin(self.reselect_and_sync(manager)).await;
            }
        }

        /// Fetches updated media properties with a bounded IPC timeout.
        ///
        /// Returns `true` when the active track changed so callers immediately re-read timeline
        /// properties (avoiding a `TimelinePropertiesChanged`-before-`MediaPropertiesChanged`
        /// race that would otherwise leave `duration_ms = 0`).
        async fn refresh_media_properties(&mut self, publish_if_same_track: bool) -> bool {
            let Some((gen_id, source_app_id, session)) = self
                .bound
                .as_ref()
                .map(|b| (b.generation, b.source_app_id.clone(), b.session.clone()))
            else {
                return false;
            };

            let props_op = match session.TryGetMediaPropertiesAsync() {
                Ok(op) => op,
                Err(err) => {
                    tracing::debug!(?err, "TryGetMediaPropertiesAsync call failed");
                    return false;
                }
            };
            let props: SmtcMediaProperties =
                match tokio::time::timeout(SMTC_IPC_TIMEOUT, props_op).await {
                    Ok(Ok(p)) => p,
                    Ok(Err(err)) => {
                        tracing::debug!(?err, "TryGetMediaPropertiesAsync await failed");
                        return false;
                    }
                    Err(_) => {
                        tracing::warn!(
                            source_app_id = %source_app_id,
                            "[smtc-worker] TryGetMediaPropertiesAsync timed out"
                        );
                        return false;
                    }
                };

            // Discard result if session switched while awaiting media properties.
            if self.bound.as_ref().is_none_or(|b| b.generation != gen_id) {
                return false;
            }

            let title = props
                .Title()
                .map(|s| s.to_string_lossy().trim().to_owned())
                .unwrap_or_default();
            let artist = props
                .Artist()
                .map(|s| s.to_string_lossy().trim().to_owned())
                .unwrap_or_default();
            let album = props
                .AlbumTitle()
                .map(|s| s.to_string_lossy().trim().to_owned())
                .unwrap_or_default();
            let thumb_ref = props.Thumbnail().ok();

            if !thumbnail::has_meaningful_metadata(&title, &artist, &album)
                && let Some(existing) = &self.current_snapshot
                && existing.source_app_id() == source_app_id
                && thumbnail::has_meaningful_metadata(
                    existing.title(),
                    existing.artist(),
                    existing.album(),
                )
            {
                // Preserve previous metadata during transient track-change empty frames.
                return false;
            }

            let fp = thumbnail::track_fingerprint(&source_app_id, &title, &artist, &album);
            self.thumb_cache.on_track_changed(&fp);
            let cached_thumb = self.thumb_cache.current_bytes_for(&fp);

            if self.thumb_cache.should_fetch(&fp, thumb_ref.is_some())
                && let Some(reference) = thumb_ref
            {
                self.thumb_cache.mark_in_flight(fp.clone());
                let tx = self.thumb_tx.clone();
                let fp_clone = fp.clone();
                tokio::task::spawn_local(async move {
                    let bytes = match tokio::time::timeout(
                        THUMBNAIL_TASK_TIMEOUT,
                        thumbnail::read_thumbnail_async(reference),
                    )
                    .await
                    {
                        Ok(Ok(data)) => data,
                        Ok(Err(err)) => {
                            tracing::debug!(?err, "failed to read SMTC thumbnail stream");
                            None
                        }
                        Err(_) => {
                            tracing::warn!("[smtc-worker] SMTC thumbnail read timed out");
                            None
                        }
                    };
                    let _ = tx.send(ThumbResult {
                        generation: gen_id,
                        fingerprint: fp_clone,
                        bytes,
                    });
                });
            }

            let (next, track_changed) = match self.current_snapshot.take() {
                Some(prev) => {
                    let same_track = prev.track_fingerprint() == fp;
                    let (dur_ms, pos_ms, anchor) = if same_track {
                        (
                            prev.duration_ms(),
                            prev.position_ms(),
                            prev.timeline_anchor().unwrap_or_else(Instant::now),
                        )
                    } else {
                        (0, 0, Instant::now())
                    };
                    let snap = MediaSnapshot::new(source_app_id, title, artist)
                        .with_album(album)
                        .with_optional_thumbnail_bytes(cached_thumb)
                        .with_status(prev.status())
                        .with_duration_ms(dur_ms)
                        .with_position_ms(pos_ms)
                        .with_playback_rate(prev.playback_rate())
                        .with_timeline_anchor(anchor);
                    (snap, !same_track)
                }
                None => (
                    MediaSnapshot::new(source_app_id, title, artist)
                        .with_album(album)
                        .with_optional_thumbnail_bytes(cached_thumb)
                        .with_timeline_anchor(Instant::now()),
                    true,
                ),
            };
            self.current_snapshot = Some(next);
            if !track_changed && publish_if_same_track {
                self.publish_current();
            }
            track_changed
        }

        /// Refreshes playback status and timeline properties for the currently bound session.
        /// Returns `false` if the session reported `Closed` and needs reselection.
        fn refresh_playback_and_timeline(&mut self) -> bool {
            let Some((source_app_id, session)) = self
                .bound
                .as_ref()
                .map(|b| (b.source_app_id.clone(), b.session.clone()))
            else {
                return true;
            };

            let prev_snapshot = self.current_snapshot.clone();
            let prev_status = prev_snapshot
                .as_ref()
                .map_or(PlaybackStatus::Paused, |s| s.status());

            let (status, rate) = match session.GetPlaybackInfo() {
                Ok(info) => {
                    let raw_status = info.PlaybackStatus().unwrap_or(SmtcPlaybackStatus::Opened);
                    let Some(mapped) = map_playback_status(raw_status, prev_status) else {
                        return false;
                    };
                    let rate = info
                        .PlaybackRate()
                        .ok()
                        .and_then(|r| r.Value().ok())
                        .map_or(1.0, sanitize_playback_rate);
                    (mapped, rate)
                }
                Err(err) => {
                    tracing::debug!(?err, "GetPlaybackInfo failed");
                    (
                        prev_status,
                        prev_snapshot.as_ref().map_or(1.0, |s| s.playback_rate()),
                    )
                }
            };

            let now = Instant::now();
            let (duration_ms, position_ms, anchor, autonomous) = match session
                .GetTimelineProperties()
            {
                Ok(tl) => {
                    let start_ms = tl
                        .StartTime()
                        .map(|t| ticks_100ns_to_ms(t.Duration))
                        .unwrap_or(0);
                    let end_ms = tl
                        .EndTime()
                        .map(|t| ticks_100ns_to_ms(t.Duration))
                        .unwrap_or(0);
                    let dur_ms = end_ms.saturating_sub(start_ms);
                    let raw_pos_ms = tl
                        .Position()
                        .map(|t| ticks_100ns_to_ms(t.Duration).saturating_sub(start_ms))
                        .unwrap_or(0);
                    let last_updated_ft =
                        tl.LastUpdatedTime().map(|dt| dt.UniversalTime).unwrap_or(0);

                    if dur_ms == 0 && raw_pos_ms == 0 && last_updated_ft == 0 {
                        let carried = prev_snapshot
                            .as_ref()
                            .map_or((0, 0), |p| (p.duration_ms(), p.current_position_ms(now)));
                        (carried.0, carried.1, now, true)
                    } else {
                        let adjusted_pos = if let Some(now_ft) = current_windows_filetime_100ns() {
                            adjust_baseline_for_filetime(
                                raw_pos_ms,
                                dur_ms,
                                rate,
                                status,
                                last_updated_ft,
                                now_ft,
                            )
                        } else if dur_ms == 0 {
                            raw_pos_ms
                        } else {
                            raw_pos_ms.min(dur_ms)
                        };
                        (dur_ms, adjusted_pos, now, false)
                    }
                }
                Err(err) => {
                    tracing::debug!(?err, "GetTimelineProperties failed");
                    match &prev_snapshot {
                        Some(prev) => {
                            (prev.duration_ms(), prev.current_position_ms(now), now, true)
                        }
                        None => (0, 0, now, true),
                    }
                }
            };

            let status_changed = prev_snapshot
                .as_ref()
                .is_none_or(|p| p.status() != status || p.duration_ms() != duration_ms);
            if status_changed || autonomous {
                tracing::debug!(
                    status = ?status,
                    duration_ms,
                    position_ms,
                    autonomous,
                    "[smtc-worker] timeline synced"
                );
            }

            let updated = match prev_snapshot {
                Some(prev) => prev
                    .with_status(status)
                    .with_duration_ms(duration_ms)
                    .with_position_ms(position_ms)
                    .with_playback_rate(rate)
                    .with_timeline_anchor(anchor),
                None => MediaSnapshot::new(source_app_id, "", "")
                    .with_status(status)
                    .with_duration_ms(duration_ms)
                    .with_position_ms(position_ms)
                    .with_playback_rate(rate)
                    .with_timeline_anchor(anchor),
            };
            self.current_snapshot = Some(updated);
            self.publish_current();
            true
        }

        fn apply_thumbnail_result(&mut self, res: ThumbResult) {
            if self
                .bound
                .as_ref()
                .is_none_or(|b| b.generation != res.generation)
            {
                return;
            }
            let Some(current) = &self.current_snapshot else {
                return;
            };
            if current.track_fingerprint() != res.fingerprint {
                self.thumb_cache.clear_in_flight(&res.fingerprint);
                return;
            }

            let has_bytes = res.bytes.as_ref().is_some_and(|b| !b.is_empty());
            self.thumb_cache.store(res.fingerprint, res.bytes);
            if has_bytes
                && let Some(bytes) = self
                    .thumb_cache
                    .current_bytes_for(current.track_fingerprint())
                && let Some(snap) = self.current_snapshot.take()
            {
                self.current_snapshot = Some(snap.with_thumbnail_bytes(bytes));
                self.publish_current();
            }
        }
    }

    fn should_publish_change(cur: &MediaSessionState, next: &MediaSessionState) -> bool {
        if cur != next {
            return true;
        }
        if let (MediaSessionState::Active(old), MediaSessionState::Active(new)) = (cur, next)
            && new.status() == PlaybackStatus::Playing
            && let Some(new_anchor) = new.timeline_anchor()
        {
            return old
                .current_position_ms(new_anchor)
                .abs_diff(new.position_ms())
                >= PLAYING_SEEK_PUBLISH_THRESHOLD_MS;
        }
        false
    }

    /// Maps WinRT playback status without ever converting `Paused`/`Stopped`/`Changing` into `NoSession`.
    fn map_playback_status(
        raw: SmtcPlaybackStatus,
        previous: PlaybackStatus,
    ) -> Option<PlaybackStatus> {
        if raw == SmtcPlaybackStatus::Playing {
            Some(PlaybackStatus::Playing)
        } else if raw == SmtcPlaybackStatus::Paused {
            Some(PlaybackStatus::Paused)
        } else if raw == SmtcPlaybackStatus::Stopped {
            Some(PlaybackStatus::Stopped)
        } else if raw == SmtcPlaybackStatus::Changing || raw == SmtcPlaybackStatus::Opened {
            Some(previous)
        } else if raw == SmtcPlaybackStatus::Closed {
            None
        } else {
            Some(previous)
        }
    }

    async fn run_smtc_loop(
        filter: SessionFilterConfig,
        state_tx: watch::Sender<MediaSessionState>,
        mut cmd_rx: mpsc::UnboundedReceiver<WorkerCommand>,
        startup_tx: std_mpsc::SyncSender<Result<(), MediaSmtcError>>,
    ) {
        let manager = match SmtcManager::RequestAsync() {
            Ok(op) => match tokio::time::timeout(SMTC_STARTUP_TIMEOUT, op).await {
                Ok(Ok(mgr)) => mgr,
                Ok(Err(err)) => {
                    let _ = startup_tx.send(Err(MediaSmtcError::WinRtError(err.to_string())));
                    return;
                }
                Err(_) => {
                    let _ = startup_tx.send(Err(MediaSmtcError::WinRtError(
                        "SmtcManager::RequestAsync timed out".to_owned(),
                    )));
                    return;
                }
            },
            Err(err) => {
                let _ = startup_tx.send(Err(MediaSmtcError::WinRtError(err.to_string())));
                return;
            }
        };

        let (event_tx, mut event_rx) = mpsc::unbounded_channel();
        let (thumb_tx, mut thumb_rx) = mpsc::unbounded_channel();

        let _manager_guard = match ManagerGuard::subscribe(manager.clone(), &event_tx) {
            Ok(guard) => guard,
            Err(err) => {
                let _ = startup_tx.send(Err(err));
                return;
            }
        };

        let _ = startup_tx.send(Ok(()));

        let mut worker = SmtcWorkerState::new(filter, state_tx, event_tx, thumb_tx);
        let mut paused = false;
        let _ = worker.reselect_and_sync(&manager).await;

        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(WorkerCommand::Shutdown) | None => break,
                        Some(WorkerCommand::SetPaused(next_paused)) => {
                            if paused != next_paused {
                                paused = next_paused;
                                if paused {
                                    worker.clear_bound_session("SMTC worker paused by user toggle");
                                } else {
                                    let _ = worker.reselect_and_sync(&manager).await;
                                }
                            }
                        }
                        Some(WorkerCommand::UpdateFilter(next_filter)) => {
                            worker.filter = next_filter;
                            if !paused {
                                let _ = worker.reselect_and_sync(&manager).await;
                            }
                        }
                        Some(ctrl @ (WorkerCommand::PlayPause | WorkerCommand::Next | WorkerCommand::Previous)) => {
                            if paused {
                                continue;
                            }
                            if let Some(bound) = &worker.bound {
                                let status = worker.current_snapshot.as_ref().map(|s| s.status());
                                dispatch_transport_command(
                                    bound.session.clone(),
                                    bound.source_app_id.clone(),
                                    status,
                                    ctrl,
                                );
                            } else {
                                tracing::warn!(
                                    ?ctrl,
                                    "[smtc-worker] ignored transport command because no session is bound"
                                );
                            }
                        }
                    }
                }
                Some(first_ev) = event_rx.recv() => {
                    if paused {
                        while event_rx.try_recv().is_ok() {}
                        continue;
                    }
                    let mut need_reselect = false;
                    let mut need_media = false;
                    let mut need_playback = false;
                    let mut need_timeline = false;

                    let mut apply_ev = |ev: WorkerEvent, bound_gen: Option<u64>| match ev {
                        WorkerEvent::Sessions | WorkerEvent::CurrentSession => {
                            need_reselect = true;
                        }
                        WorkerEvent::MediaProperties(gen_id)
                            if bound_gen == Some(gen_id) =>
                        {
                            need_media = true;
                        }
                        WorkerEvent::PlaybackInfo(gen_id)
                            if bound_gen == Some(gen_id) =>
                        {
                            need_playback = true;
                        }
                        WorkerEvent::TimelineProperties(gen_id)
                            if bound_gen == Some(gen_id) =>
                        {
                            need_timeline = true;
                        }
                        _ => {}
                    };

                    let cur_gen = worker.bound.as_ref().map(|b| b.generation);
                    apply_ev(first_ev, cur_gen);
                    while let Ok(next_ev) = event_rx.try_recv() {
                        apply_ev(next_ev, cur_gen);
                    }

                    let mut switched_or_cleared = false;
                    if need_reselect {
                        let outcome = worker.reselect_and_sync(&manager).await;
                        switched_or_cleared = outcome != ReselectOutcome::KeptSame;
                    }
                    if !switched_or_cleared {
                        if need_media {
                            let defer_publish = need_playback || need_timeline;
                            if worker.refresh_media_properties(!defer_publish).await {
                                need_timeline = true;
                            }
                        }
                        if (need_playback || need_timeline) && !worker.refresh_playback_and_timeline() {
                            let _ = worker.reselect_and_sync(&manager).await;
                        }
                    }
                }
                Some(thumb_res) = thumb_rx.recv() => {
                    if !paused {
                        worker.apply_thumbnail_result(thumb_res);
                    }
                }
            }
        }

        worker.clear_bound_session("SMTC worker shutting down");
    }

    pub(super) fn spawn_worker_windows(
        filter: SessionFilterConfig,
    ) -> Result<
        (
            watch::Receiver<MediaSessionState>,
            mpsc::UnboundedSender<WorkerCommand>,
        ),
        MediaSmtcError,
    > {
        let (state_tx, state_rx) = watch::channel(MediaSessionState::NoSession);
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (startup_tx, startup_rx) = std_mpsc::sync_channel::<Result<(), MediaSmtcError>>(1);

        std::thread::Builder::new()
            .name(WORKER_THREAD_NAME.to_owned())
            .spawn(move || {
                let _com_guard = match ComMtaGuard::init() {
                    Ok(guard) => guard,
                    Err(err) => {
                        let _ = startup_tx.send(Err(err));
                        return;
                    }
                };

                let rt = match tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(err) => {
                        let _ = startup_tx.send(Err(MediaSmtcError::WinRtError(err.to_string())));
                        return;
                    }
                };

                let local_set = LocalSet::new();
                rt.block_on(
                    local_set.run_until(run_smtc_loop(filter, state_tx, cmd_rx, startup_tx)),
                );
            })
            .map_err(|err| MediaSmtcError::WinRtError(err.to_string()))?;

        match startup_rx.recv_timeout(SMTC_STARTUP_TIMEOUT + Duration::from_secs(1)) {
            Ok(Ok(())) => Ok((state_rx, cmd_tx)),
            Ok(Err(err)) => Err(err),
            Err(std_mpsc::RecvTimeoutError::Timeout) => Err(MediaSmtcError::WinRtError(
                "SMTC worker startup timed out".to_owned(),
            )),
            Err(std_mpsc::RecvTimeoutError::Disconnected) => {
                Err(MediaSmtcError::WorkerDisconnected)
            }
        }
    }
}
