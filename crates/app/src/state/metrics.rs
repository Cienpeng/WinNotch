use core_state::{NotchState, StateEvent};
use lyrics::{LyricController, TrackQuery};
use media_smtc::{MediaSessionState, MediaSnapshot, PlaybackStatus};
use win_platform::PhysicalRect;

use super::AppRuntime;

impl AppRuntime {
    /// Re-evaluates the cached live SMTC session against the current `media_lyrics` toggle.
    pub(crate) fn reapply_live_media(&mut self) {
        let prev = self.state.notch_state();
        self.reapply_live_media_with_prev(prev);
    }

    /// Re-evaluates the cached live SMTC session against the current `media_lyrics` toggle,
    /// comparing against `prev_effective` captured before toggling config.
    pub(super) fn reapply_live_media_with_prev(&mut self, prev_effective: NotchState) {
        let cached = self.live_media.clone();
        self.update_live_media_with_prev(cached, prev_effective);
    }

    /// Synchronizes a new live SMTC session snapshot into `AppState` and triggers async lyric lookup.
    pub(crate) fn update_live_media(&mut self, session: MediaSessionState) {
        let prev_effective = self.state.notch_state();
        self.update_live_media_with_prev(session, prev_effective);
    }

    fn update_live_media_with_prev(
        &mut self,
        session: MediaSessionState,
        prev_effective: NotchState,
    ) {
        let media_enabled = self.state.config().features().media_lyrics();
        let live_notch = if !media_enabled {
            let had_request = self.last_lyric_request.take().is_some();
            if let Some(ctrl) = &self.lyric_controller
                && (had_request || !matches!(ctrl.state(), lyrics::TrackLyricsState::Idle))
            {
                ctrl.clear();
            }
            NotchState::Idle
        } else {
            match &session {
                MediaSessionState::NoSession => {
                    if self.last_lyric_request.take().is_some()
                        && let Some(ctrl) = &self.lyric_controller
                    {
                        ctrl.clear();
                    }
                    NotchState::Idle
                }
                MediaSessionState::Active(snapshot) => {
                    let fp = snapshot.track_fingerprint();
                    let dur_ms = snapshot.duration_ms();
                    let needs_request = match &self.last_lyric_request {
                        None => true,
                        Some((prev_fp, _)) if prev_fp != fp => true,
                        Some((_, prev_dur)) => {
                            let dur_changed = (*prev_dur == 0 && dur_ms > 0)
                                || (*prev_dur > 0
                                    && dur_ms > 0
                                    && prev_dur.abs_diff(dur_ms) > lyrics::MAX_DURATION_DIFF_MS);
                            dur_changed
                                && !lyric_state_matches_duration(
                                    self.lyric_controller.as_ref(),
                                    fp,
                                    dur_ms,
                                )
                        }
                    };
                    if needs_request {
                        let fp_owned = fp.to_owned();
                        self.last_lyric_request = Some((fp_owned.clone(), dur_ms));
                        if let Some(ctrl) = &self.lyric_controller {
                            ctrl.request_track(fp_owned, build_track_query(snapshot));
                        }
                    }
                    match snapshot.status() {
                        PlaybackStatus::Playing => NotchState::MediaPlaying,
                        PlaybackStatus::Paused | PlaybackStatus::Stopped => NotchState::MediaPaused,
                    }
                }
            }
        };
        self.live_media = session;
        if self.state.set_live_notch_state(live_notch) || prev_effective != self.state.notch_state()
        {
            let next_effective = self.state.notch_state();
            log_if_switched_to_idle(
                "live SMTC reported NoSession",
                prev_effective,
                next_effective,
            );
            self.event_bus
                .publish_event(StateEvent::NotchStateChanged(next_effective));
        }
    }

    pub(super) fn recompute_notch_hit_rect(&mut self) {
        let Some(hit_logical) = self.last_notch_hit_logical else {
            return;
        };
        let scale =
            if self.last_notch_scale_factor.is_finite() && self.last_notch_scale_factor > 0.0 {
                self.last_notch_scale_factor
            } else {
                self.notch_monitor.map_or(1.0, |m| m.scale_factor)
            };
        let phys_w = (hit_logical.0 * scale).round().max(0.0) as i32;
        let phys_h = (hit_logical.1 * scale).round().max(0.0) as i32;

        if let Some(win_rect) = self.notch_window_rect {
            let rect = if phys_w <= 0 || phys_h <= 0 {
                PhysicalRect::new(win_rect.x + (win_rect.width / 2), win_rect.y, 0, 0)
            } else {
                win_rect.centered_top_subrect(phys_w, phys_h)
            };
            self.notch_hit_rect = Some(rect);
        } else if let Some(monitor) = self.notch_monitor {
            let rect = if phys_w <= 0 || phys_h <= 0 {
                PhysicalRect::new(monitor.physical_bounds.x, monitor.physical_bounds.y, 0, 0)
            } else {
                monitor.top_center_rect_with_scale(hit_logical.0, hit_logical.1, scale)
            };
            self.notch_hit_rect = Some(rect);
        }
    }
}

fn lyric_state_matches_duration(ctrl: Option<&LyricController>, fp: &str, dur_ms: u64) -> bool {
    matches!(
        ctrl.map(LyricController::state),
        Some(lyrics::TrackLyricsState::Ready { fingerprint, lyrics })
            if fingerprint == fp
                && lyrics.lines.len() >= lyrics::MIN_VALID_LYRIC_LINES
                && lyrics.duration_matches(Some(dur_ms), lyrics::MAX_DURATION_DIFF_MS)
    )
}

pub(super) fn build_track_query(snapshot: &MediaSnapshot) -> TrackQuery {
    let mut query = TrackQuery::new(snapshot.title(), snapshot.artist());
    if !snapshot.album().trim().is_empty() {
        query = query.with_album(snapshot.album().trim());
    }
    if snapshot.duration_ms() > 0 {
        query = query.with_duration_ms(snapshot.duration_ms());
    }
    query
}

#[cfg(debug_assertions)]
pub(super) fn log_if_switched_to_idle(reason: &'static str, prev: NotchState, next: NotchState) {
    if next == NotchState::Idle && prev != NotchState::Idle {
        tracing::debug!(
            reason,
            ?prev,
            ?next,
            "[app-state] notch_state switched to Idle"
        );
    }
}

#[cfg(not(debug_assertions))]
#[inline]
pub(super) fn log_if_switched_to_idle(_reason: &'static str, _prev: NotchState, _next: NotchState) {
}
