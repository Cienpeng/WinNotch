use std::time::{Duration, Instant};
#[cfg(not(debug_assertions))]
use std::time::{SystemTime, UNIX_EPOCH};

use agent_status::ActiveAgentView;
#[cfg(debug_assertions)]
use core_state::NotchState;
use core_state::{EventBus, EventRecvError, StateEvent};
use gpui_kit::{AsyncApp, Context, Task};
use lyrics::{LyricController, TrackLyricsState};
use media_smtc::SmtcController;
use tokio::sync::watch;
use win_platform::TelemetryReceiver;

#[cfg(debug_assertions)]
use crate::theme::MOCK_LYRIC_INTERVAL_SECS;

use super::NotchView;

/// Computes the exact delay until the next wall-clock minute boundary (with a 100ms cushion)
/// so the idle notch clock wakes once per minute instead of every 5 seconds.
#[cfg(not(debug_assertions))]
fn duration_until_next_minute() -> Duration {
    let Ok(since_epoch) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return Duration::from_secs(30);
    };
    let secs_into_min = since_epoch.as_secs() % 60;
    let remaining_ms = (60 - secs_into_min)
        .saturating_mul(1_000)
        .saturating_sub(since_epoch.subsec_millis() as u64)
        .saturating_add(100);
    Duration::from_millis(remaining_ms.clamp(1_000, 60_100))
}

impl NotchView {
    pub(super) fn spawn_event_listener(event_bus: EventBus, cx: &mut Context<Self>) -> Task<()> {
        let mut rx = event_bus.subscribe();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            loop {
                match rx.recv().await {
                    Ok(StateEvent::QuitRequested) | Err(EventRecvError::Closed) => break,
                    Err(EventRecvError::Lagged(skipped)) => {
                        tracing::warn!(skipped, "[notch-ui] EventBus lagged; resyncing full state");
                        if this
                            .update(cx, |view, cx| {
                                view.resync_from_runtime(cx);
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(event) => {
                        let relevant = matches!(
                            event,
                            StateEvent::ConfigChanged(_)
                                | StateEvent::AvoidStageChanged(_)
                                | StateEvent::NotchStateChanged(_)
                                | StateEvent::BlackholeDragActiveChanged(_)
                                | StateEvent::BlackholeCountChanged(_)
                                | StateEvent::BlackholeFilesIngested { .. }
                                | StateEvent::PinFeedback { .. }
                                | StateEvent::StickyNotesChanged
                                | StateEvent::ServicesChanged
                        ) || {
                            #[cfg(debug_assertions)]
                            {
                                matches!(event, StateEvent::DebugNotchOverrideChanged(_))
                            }
                            #[cfg(not(debug_assertions))]
                            {
                                false
                            }
                        };
                        if !relevant {
                            continue;
                        }
                        if this
                            .update(cx, |view, cx| {
                                view.apply_state_event(event, cx);
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        })
    }

    pub(super) fn spawn_media_listener(
        controller: SmtcController,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let mut rx = controller.subscribe();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            while rx.changed().await.is_ok() {
                let next_media = rx.borrow_and_update().clone();
                if this
                    .update(cx, |view, cx| {
                        view.live_media = next_media;
                        if !view.config.features().media_lyrics() {
                            return;
                        }
                        view.cover_cache.sync_async(&view.live_media, cx);
                        view.cached_media.invalidate();
                        view.last_frame_at = Instant::now();
                        if !view.is_visually_hidden() {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
    }

    pub(super) fn spawn_lyric_listener(
        controller: LyricController,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let mut rx = controller.subscribe();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            while rx.changed().await.is_ok() {
                let next_lyrics = rx.borrow_and_update().clone();
                match &next_lyrics {
                    TrackLyricsState::Ready {
                        fingerprint,
                        lyrics,
                    } => {
                        tracing::debug!(
                            fingerprint = %fingerprint,
                            source = %lyrics.source,
                            lines = lyrics.lines.len(),
                            has_translation = lyrics.has_translation(),
                            "[notch-ui] lyrics applied (Ready)"
                        );
                    }
                    TrackLyricsState::Unavailable { fingerprint } => {
                        tracing::debug!(
                            fingerprint = %fingerprint,
                            lines = 0,
                            "[notch-ui] lyrics applied (Unavailable -> fallback title/artist)"
                        );
                    }
                    TrackLyricsState::Loading { .. } | TrackLyricsState::Idle => {}
                }
                if this
                    .update(cx, |view, cx| {
                        view.live_lyrics = next_lyrics;
                        if !view.config.features().media_lyrics() {
                            view.live_lyrics = TrackLyricsState::Idle;
                            return;
                        }
                        view.cached_media.invalidate();
                        view.last_frame_at = Instant::now();
                        if !view.is_visually_hidden() {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
    }

    pub(super) fn spawn_telemetry_listener(
        mut rx: TelemetryReceiver,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            while rx.changed().await {
                let next = rx.current();
                if this
                    .update(cx, |view, cx| {
                        if view.apply_telemetry_snapshot(next, cx) && !view.is_visually_hidden() {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
    }

    pub(super) fn spawn_agent_listener(
        mut rx: watch::Receiver<Option<ActiveAgentView>>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            while rx.changed().await.is_ok() {
                let next = rx.borrow_and_update().clone();
                if this
                    .update(cx, |view, cx| {
                        view.apply_active_agent(next, cx);
                        if !view.is_visually_hidden() {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
    }

    pub(super) fn spawn_clock_ticker(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            loop {
                #[cfg(debug_assertions)]
                let interval = Duration::from_secs(MOCK_LYRIC_INTERVAL_SECS);
                #[cfg(not(debug_assertions))]
                let interval = duration_until_next_minute();
                cx.background_executor().timer(interval).await;
                if this
                    .update(cx, |view, cx| {
                        let mut changed = false;
                        #[cfg(debug_assertions)]
                        if view.debug_override.is_some() {
                            let playing = view.notch_state == NotchState::MediaPlaying
                                || (view.notch_state == NotchState::MediaExpanded
                                    && view.mock_media.expanded_playing);
                            if playing {
                                view.mock_media
                                    .advance_secs(MOCK_LYRIC_INTERVAL_SECS as u32);
                                changed = true;
                            }
                        }
                        let hhmm = win_platform::local_clock_hhmm();
                        if hhmm != view.cached_hhmm {
                            view.cached_hhmm = hhmm;
                            changed = true;
                        }
                        if changed && !view.is_visually_hidden() {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
    }
}
