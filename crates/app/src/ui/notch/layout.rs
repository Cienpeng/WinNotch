use agent_status::ActiveAgentView;
use core_state::{AppCommand, EventBus, HoverAction, IdleMode, NotchAvoidStage, NotchState};
use gpui_kit::{AnyElement, IntoElement as _};

use crate::theme::{
    AGENT_STATUS_SIZE, BLACKHOLE_FEEDBACK_SIZE, HIDDEN_SIZE, IDLE_AUTOHIDE_TRIGGER_SIZE,
    IDLE_EXPANDED_HEIGHT, IDLE_MINIMAL_SIZE, IDLE_SYSBAR_SIZE, MEDIA_EXPANDED_SIZE, MEDIA_HEIGHT,
    PIN_FEEDBACK_SIZE, STICKY_NOTE_SIZE, idle_expanded_width, notch_hit_width, scaled, scaled_size,
};

use crate::ui::common::ClickCallback;

use super::agent_view;
use super::controls::{MediaControlHandlers, render_media_expanded};
use super::drop_hub::{DropTarget, DropToast, drop_hub_body_size};
use super::drop_hub_actions::DropHubSlotHandlers;
use super::drop_hub_view;
use super::idle_view::{self, PetSlotProps};
use super::lyrics_view;
use super::marquee::MarqueeFrame;
use super::media_model::ActiveMediaDisplay;
use super::pin_feedback_view::{self, PinNotchFeedback};
use super::sticky_note_view::{self, StickyMarqueeFrame};
use win_platform::TelemetrySnapshot;

/// Resolved visual mode combining SMTC/mock playback state with top-edge avoidance stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EffectiveNotchState {
    Hidden,
    IdleMinimal,
    IdleAutoHide,
    IdleSystemBar,
    IdleAgentStatus,
    StickyNote,
    IdleExpanded,
    DropHub {
        slot_count: usize,
        pet_enabled: bool,
    },
    DropToast,
    PinFeedback,
    MediaPlaying,
    MediaPaused,
    MediaExpanded {
        playing: bool,
    },
}

/// Quantized cache key to avoid redundant `AppRuntime::sync_notch_hit_metrics` updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HitSyncKey {
    hit: (i32, i32),
    anchor: (i32, i32),
    scale_pct: i32,
}

impl HitSyncKey {
    pub(super) fn from_metrics(
        hit_logical: (f32, f32),
        anchor_logical: (f32, f32),
        scale_factor: f32,
    ) -> Self {
        Self {
            hit: (hit_logical.0.round() as i32, hit_logical.1.round() as i32),
            anchor: (
                anchor_logical.0.round() as i32,
                anchor_logical.1.round() as i32,
            ),
            scale_pct: (scale_factor * 100.0).round() as i32,
        }
    }
}

/// Combines `NotchState`, `IdleMode`, `NotchAvoidStage`, drop-hub flags, play toggle, and hover availability.
#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_effective_state(
    notch_state: NotchState,
    idle_mode: IdleMode,
    avoid_stage: NotchAvoidStage,
    expanded_playing: bool,
    drop_hub_active: bool,
    drop_slot_count: usize,
    pet_enabled: bool,
    drop_toast_active: bool,
    pin_feedback_active: bool,
    has_hover_actions: bool,
    has_active_agent: bool,
    has_sticky_note: bool,
) -> EffectiveNotchState {
    if avoid_stage == NotchAvoidStage::FullscreenHidden || notch_state == NotchState::Hidden {
        return EffectiveNotchState::Hidden;
    }
    if (avoid_stage == NotchAvoidStage::DragWake || drop_hub_active) && drop_slot_count > 0 {
        return EffectiveNotchState::DropHub {
            slot_count: drop_slot_count,
            pet_enabled,
        };
    }
    if drop_toast_active {
        return EffectiveNotchState::DropToast;
    }
    if pin_feedback_active {
        return EffectiveNotchState::PinFeedback;
    }
    if avoid_stage == NotchAvoidStage::GhostRetracted {
        return EffectiveNotchState::Hidden;
    }
    if has_active_agent {
        return EffectiveNotchState::IdleAgentStatus;
    }
    if has_sticky_note {
        return EffectiveNotchState::StickyNote;
    }
    let hovered = avoid_stage == NotchAvoidStage::HoverExpanded;
    match (notch_state, hovered) {
        (NotchState::MediaExpanded, _) => EffectiveNotchState::MediaExpanded {
            playing: expanded_playing,
        },
        (NotchState::MediaPlaying, true) => EffectiveNotchState::MediaExpanded { playing: true },
        (NotchState::MediaPlaying, false) => EffectiveNotchState::MediaPlaying,
        (NotchState::MediaPaused, true) => EffectiveNotchState::MediaExpanded { playing: false },
        (NotchState::MediaPaused, false) => EffectiveNotchState::MediaPaused,
        (NotchState::Idle, true) if has_hover_actions => EffectiveNotchState::IdleExpanded,
        (NotchState::Idle, _) => match idle_mode {
            IdleMode::MinimalNotch => EffectiveNotchState::IdleMinimal,
            IdleMode::AutoHide => EffectiveNotchState::IdleAutoHide,
            IdleMode::SystemBar => EffectiveNotchState::IdleSystemBar,
        },
        (NotchState::Hidden, _) => EffectiveNotchState::Hidden,
    }
}

/// Returns `(body_width, height)` targets scaled by `ui_scale`.
pub(super) fn target_geometry(
    effective: EffectiveNotchState,
    media_width: f32,
    hover_action_count: usize,
    ui_scale: f32,
) -> (f32, f32) {
    match effective {
        EffectiveNotchState::Hidden | EffectiveNotchState::IdleAutoHide => {
            (scaled(HIDDEN_SIZE.0, ui_scale), 0.0)
        }
        EffectiveNotchState::IdleMinimal => scaled_size(IDLE_MINIMAL_SIZE, ui_scale),
        EffectiveNotchState::IdleSystemBar => scaled_size(IDLE_SYSBAR_SIZE, ui_scale),
        EffectiveNotchState::IdleAgentStatus => scaled_size(AGENT_STATUS_SIZE, ui_scale),
        EffectiveNotchState::StickyNote => scaled_size(STICKY_NOTE_SIZE, ui_scale),
        EffectiveNotchState::IdleExpanded => scaled_size(
            (
                idle_expanded_width(hover_action_count),
                IDLE_EXPANDED_HEIGHT,
            ),
            ui_scale,
        ),
        EffectiveNotchState::DropHub {
            slot_count,
            pet_enabled,
        } => scaled_size(drop_hub_body_size(slot_count, pet_enabled), ui_scale),
        EffectiveNotchState::DropToast => scaled_size(BLACKHOLE_FEEDBACK_SIZE, ui_scale),
        EffectiveNotchState::PinFeedback => scaled_size(PIN_FEEDBACK_SIZE, ui_scale),
        EffectiveNotchState::MediaPlaying | EffectiveNotchState::MediaPaused => {
            (media_width, scaled(MEDIA_HEIGHT, ui_scale))
        }
        EffectiveNotchState::MediaExpanded { .. } => scaled_size(MEDIA_EXPANDED_SIZE, ui_scale),
    }
}

/// Returns the non-retracted resting interactive anchor `(hit_width, height)` scaled by `ui_scale`.
pub(super) fn resting_anchor_size(
    notch_state: NotchState,
    idle_mode: IdleMode,
    media_width: f32,
    ui_scale: f32,
) -> (f32, f32) {
    match notch_state {
        NotchState::Idle => match idle_mode {
            IdleMode::MinimalNotch => {
                let (bw, h) = scaled_size(IDLE_MINIMAL_SIZE, ui_scale);
                (notch_hit_width(bw, h, ui_scale), h)
            }
            IdleMode::AutoHide => scaled_size(IDLE_AUTOHIDE_TRIGGER_SIZE, ui_scale),
            IdleMode::SystemBar => {
                let (bw, h) = scaled_size(IDLE_SYSBAR_SIZE, ui_scale);
                (notch_hit_width(bw, h, ui_scale), h)
            }
        },
        NotchState::MediaPlaying | NotchState::MediaPaused => {
            let h = scaled(MEDIA_HEIGHT, ui_scale);
            (notch_hit_width(media_width, h, ui_scale), h)
        }
        NotchState::MediaExpanded => {
            let (bw, h) = scaled_size(MEDIA_EXPANDED_SIZE, ui_scale);
            (notch_hit_width(bw, h, ui_scale), h)
        }
        NotchState::Hidden => (0.0, 0.0),
    }
}

/// Computes `(hit_logical, anchor_logical)` scaled by `ui_scale` for `win-platform`.
pub(super) fn hit_and_anchor_metrics(
    effective: EffectiveNotchState,
    notch_state: NotchState,
    idle_mode: IdleMode,
    media_width: f32,
    hit_top_size: (f32, f32),
    ui_scale: f32,
) -> ((f32, f32), (f32, f32)) {
    let (top_width, height) = hit_top_size;
    let hit_logical = if effective == EffectiveNotchState::IdleAutoHide && height < 1.0 {
        scaled_size(IDLE_AUTOHIDE_TRIGGER_SIZE, ui_scale)
    } else if effective == EffectiveNotchState::Hidden || height < 1.0 {
        (0.0, 0.0)
    } else {
        (top_width, height)
    };
    let anchor_logical = resting_anchor_size(notch_state, idle_mode, media_width, ui_scale);
    (hit_logical, anchor_logical)
}

/// Returns `true` while live harmonic bars need continuous per-frame updates.
pub(super) fn is_spectrum_animating(effective: EffectiveNotchState) -> bool {
    matches!(
        effective,
        EffectiveNotchState::MediaPlaying | EffectiveNotchState::MediaExpanded { playing: true }
    )
}

/// Returns inner content fade opacity once animated notch height clears reveal threshold.
pub(super) fn content_fade_opacity(height: f32, ui_scale: f32) -> Option<f32> {
    if height < scaled(20.0, ui_scale) {
        return None;
    }
    Some(((height - scaled(16.0, ui_scale)) / scaled(14.0, ui_scale)).clamp(0.0, 1.0))
}

/// Dispatches an [`AppCommand`] over [`EventBus`], logging on closed channel without panicking.
pub(super) fn send_command(event_bus: &EventBus, command: AppCommand) {
    if let Err(err) = event_bus.send_command(command) {
        tracing::warn!(?err, "failed to dispatch notch command");
    }
}

/// Bundled per-frame visual inputs passed from `NotchView::render` to `render_notch_body`.
pub(super) struct NotchRenderFrame<'a> {
    pub(super) effective: EffectiveNotchState,
    pub(super) cached_hhmm: (u8, u8),
    pub(super) telemetry: TelemetrySnapshot,
    pub(super) blackhole_count: usize,
    pub(super) show_blackhole_badge: bool,
    pub(super) pet: PetSlotProps<'a>,
    pub(super) show_pet_in_music: bool,
    pub(super) hover_actions: &'a [HoverAction],
    pub(super) drop_targets: &'a [DropTarget],
    pub(super) hovered_drop_target: Option<DropTarget>,
    pub(super) drop_toast: Option<&'a DropToast>,
    pub(super) pin_feedback: Option<&'a PinNotchFeedback>,
    pub(super) active_agent: Option<&'a ActiveAgentView>,
    pub(super) agent_pulse_dim: bool,
    pub(super) sticky_frame: Option<StickyMarqueeFrame>,
    pub(super) media: Option<&'a ActiveMediaDisplay>,
    pub(super) marquee: MarqueeFrame,
    pub(super) phase_secs: f32,
    pub(super) ui_scale: f32,
    pub(super) event_bus: &'a EventBus,
}

/// Routes the resolved notch visual mode to its scaled content view.
pub(super) fn render_notch_body(
    frame: NotchRenderFrame<'_>,
    make_pet_click: impl FnOnce() -> ClickCallback,
    make_media_handlers: impl FnOnce() -> MediaControlHandlers,
    drop_handlers: DropHubSlotHandlers,
) -> Option<AnyElement> {
    let NotchRenderFrame {
        effective,
        cached_hhmm,
        telemetry,
        blackhole_count,
        show_blackhole_badge,
        pet,
        show_pet_in_music,
        hover_actions,
        drop_targets,
        hovered_drop_target,
        drop_toast,
        pin_feedback,
        active_agent,
        agent_pulse_dim,
        sticky_frame,
        media,
        marquee,
        phase_secs,
        ui_scale,
        event_bus,
    } = frame;
    Some(match effective {
        EffectiveNotchState::IdleMinimal => idle_view::render_idle_minimal(
            cached_hhmm,
            blackhole_count,
            show_blackhole_badge,
            pet,
            ui_scale,
            make_pet_click,
        )
        .into_any_element(),
        EffectiveNotchState::IdleSystemBar => idle_view::render_idle_system_bar(
            cached_hhmm,
            telemetry,
            blackhole_count,
            show_blackhole_badge,
            pet,
            ui_scale,
            make_pet_click,
        )
        .into_any_element(),
        EffectiveNotchState::IdleAgentStatus => {
            let active = active_agent?;
            let dismiss_bus = event_bus.clone();
            agent_view::render_agent_status_bar(
                active,
                agent_pulse_dim,
                pet,
                ui_scale,
                make_pet_click,
                Box::new(move |_, _, _| send_command(&dismiss_bus, AppCommand::DismissActiveAgent)),
            )
            .into_any_element()
        }
        EffectiveNotchState::StickyNote => {
            let frame = sticky_frame?;
            let unpin_bus = event_bus.clone();
            sticky_note_view::render_sticky_note_bar(
                frame,
                pet,
                ui_scale,
                make_pet_click,
                Box::new(move |_, _, cx| {
                    let bus = unpin_bus.clone();
                    cx.defer(move |_| {
                        send_command(&bus, AppCommand::UnpinActiveStickyNote);
                    });
                }),
            )
            .into_any_element()
        }
        EffectiveNotchState::IdleExpanded => {
            idle_view::render_idle_quick_bar(hover_actions, ui_scale, event_bus).into_any_element()
        }
        EffectiveNotchState::DropHub { .. } => drop_hub_view::render_drop_hub(
            drop_targets,
            hovered_drop_target,
            pet,
            ui_scale,
            drop_handlers,
        )
        .into_any_element(),
        EffectiveNotchState::DropToast => {
            drop_hub_view::render_drop_toast(drop_toast?, ui_scale).into_any_element()
        }
        EffectiveNotchState::PinFeedback => {
            let feedback = pin_feedback?;
            pin_feedback_view::render_pin_feedback(feedback, ui_scale).into_any_element()
        }
        EffectiveNotchState::MediaPlaying => lyrics_view::render_compact_media(
            media?,
            marquee,
            phase_secs,
            true,
            show_pet_in_music,
            pet,
            ui_scale,
            make_pet_click,
        )
        .into_any_element(),
        EffectiveNotchState::MediaPaused => lyrics_view::render_compact_media(
            media?,
            marquee,
            phase_secs,
            false,
            show_pet_in_music,
            pet,
            ui_scale,
            make_pet_click,
        )
        .into_any_element(),
        EffectiveNotchState::MediaExpanded { playing } => {
            render_media_expanded(media?, phase_secs, playing, ui_scale, make_media_handlers())
                .into_any_element()
        }
        EffectiveNotchState::Hidden | EffectiveNotchState::IdleAutoHide => return None,
    })
}

#[cfg(test)]
#[path = "../../../../../tests/app/ui/notch/layout_tests.rs"]
mod tests;
