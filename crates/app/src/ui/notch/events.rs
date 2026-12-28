use std::time::Instant;

use core_state::{NotchAvoidStage, NotchState, StateEvent};
use gpui_kit::{AsyncApp, Context, Task};
use lyrics::TrackLyricsState;
use media_smtc::{MediaController as _, MediaSessionState};
use win_platform::TelemetrySnapshot;

use crate::state::AppRuntime;

use super::NotchView;
use super::drop_hub::has_any_drop_hub_feature;

impl NotchView {
    pub(super) fn refresh_sticky_note_async(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.sticky_note_service.clone() else {
            return;
        };
        self._sticky_note_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            let next = cx
                .background_executor()
                .spawn(async move { service.active_pinned().ok().flatten() })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.config.features().sticky_note() {
                    view.sticky_note.set_active(next);
                    view.last_frame_at = Instant::now();
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn apply_state_event(&mut self, event: StateEvent, cx: &mut Context<Self>) {
        match event {
            StateEvent::ConfigChanged(cfg) => {
                let was_media = self.config.features().media_lyrics();
                let is_media = cfg.features().media_lyrics();
                let was_sticky = self.config.features().sticky_note();
                let is_sticky = cfg.features().sticky_note();
                let pet_enabled = cfg.features().pet();
                let drop_hub_enabled = has_any_drop_hub_feature(cfg.features());
                let pin_enabled = cfg.features().pin_window();
                self.config = cfg;
                if was_media && !is_media {
                    if self.notch_state != NotchState::Hidden {
                        self.notch_state = NotchState::Idle;
                    }
                    self.live_lyrics = TrackLyricsState::Idle;
                    self.cover_cache.clear(cx);
                    self.cached_media.clear();
                    self.marquee.clear();
                    self._anim_frame_task = None;
                    self.last_anim_tick_at = None;
                } else if !was_media && is_media {
                    self.notch_state = cx.global::<AppRuntime>().state().notch_state();
                    self.cover_cache.sync_async(&self.live_media, cx);
                    self.cached_media.invalidate();
                    self.marquee.clear();
                }
                if !drop_hub_enabled {
                    self.drop_hub.clear_drag();
                    self.drop_hub.clear_toast();
                    if self.avoid_stage != NotchAvoidStage::DragWake {
                        self.pet.set_drag_active(false, cx);
                    }
                }
                if !pin_enabled {
                    self.pin_feedback.clear();
                }
                if !pet_enabled {
                    self.pet.sync_enabled_and_visibility(false, false, cx);
                }
                if !self.config.features().agent_status() {
                    self.agent.set_active(None, cx);
                    let _ = self.pet.set_agent_state(None, cx);
                }
                if was_sticky && !is_sticky {
                    self._sticky_note_task = None;
                    self.sticky_note.set_active(None);
                    self.sticky_note.stop_timer();
                } else if !was_sticky && is_sticky {
                    self.refresh_sticky_note_async(cx);
                }
            }
            StateEvent::AvoidStageChanged(stage) => {
                let prev = self.avoid_stage;
                self.avoid_stage = stage;
                if !self.is_visually_hidden() {
                    self.cached_hhmm = win_platform::local_clock_hhmm();
                }
                if matches!(
                    stage,
                    NotchAvoidStage::GhostRetracted
                        | NotchAvoidStage::FullscreenHidden
                        | NotchAvoidStage::HoverExpanded
                ) {
                    self.sticky_note.stop_timer();
                }
                if stage == NotchAvoidStage::DragWake
                    && has_any_drop_hub_feature(self.config.features())
                {
                    self.pet.set_drag_active(true, cx);
                } else if prev == NotchAvoidStage::DragWake {
                    if !cx.has_active_drag() {
                        self.exit_drop_hub(cx);
                    } else if !self.drop_hub.drag_active() {
                        self.pet.set_drag_active(false, cx);
                    }
                }
            }
            #[cfg(debug_assertions)]
            StateEvent::DebugNotchOverrideChanged(override_state) => {
                self.debug_override = override_state;
                self.cached_media.invalidate();
                if override_state.is_none() {
                    if let Some(ctrl) = &self.media_controller {
                        self.live_media = ctrl.state();
                        if self.config.features().media_lyrics() {
                            self.cover_cache.sync_async(&self.live_media, cx);
                        }
                    }
                    if let Some(ctrl) = &self.lyric_controller {
                        self.live_lyrics = ctrl.state();
                    }
                }
            }
            StateEvent::NotchStateChanged(state) => {
                self.notch_state = state;
                if state == NotchState::Hidden {
                    self.sticky_note.stop_timer();
                } else {
                    self.cached_hhmm = win_platform::local_clock_hhmm();
                }
                #[cfg(debug_assertions)]
                let no_override = self.debug_override.is_none();
                #[cfg(not(debug_assertions))]
                let no_override = true;
                if no_override
                    && self.config.features().media_lyrics()
                    && let Some(ctrl) = &self.media_controller
                {
                    let latest = ctrl.state();
                    if latest != self.live_media {
                        self.live_media = latest;
                        self.cover_cache.sync_async(&self.live_media, cx);
                        self.cached_media.invalidate();
                    }
                }
                #[cfg(debug_assertions)]
                if state == NotchState::MediaExpanded {
                    self.mock_media.expanded_playing = true;
                }
            }
            StateEvent::BlackholeDragActiveChanged(active) => {
                if !active && !cx.has_active_drag() {
                    self.drop_hub.clear_drag();
                }
                let wake_held = active || self.avoid_stage == NotchAvoidStage::DragWake;
                self.pet.set_drag_active(wake_held, cx);
            }
            StateEvent::BlackholeCountChanged(count) => {
                self.blackhole_count = count;
            }
            StateEvent::BlackholeFilesIngested { total_count, .. } => {
                self.blackhole_count = total_count;
            }
            StateEvent::PinFeedback { kind, message } => {
                self.pin_feedback.show_feedback(kind, message, cx);
            }
            StateEvent::StickyNotesChanged => {
                if !self.config.features().sticky_note() {
                    self._sticky_note_task = None;
                    self.sticky_note.set_active(None);
                    self.sticky_note.stop_timer();
                } else {
                    self.refresh_sticky_note_async(cx);
                }
            }
            StateEvent::ServicesChanged => {
                self.sync_services_from_runtime(cx);
            }
            StateEvent::ClipboardHistoryChanged
            | StateEvent::LyricsCacheChanged
            | StateEvent::StickerBoardChanged
            | StateEvent::StickerWindowsChanged
            | StateEvent::LauncherVisibilityChanged(_)
            | StateEvent::SidebarVisibilityChanged(_)
            | StateEvent::SettingsToast { .. }
            | StateEvent::QuitRequested => {}
        }
        self.last_frame_at = Instant::now();
    }

    /// Re-synchronizes all runtime-backed state after an `EventBus` lag notification.
    pub(super) fn resync_from_runtime(&mut self, cx: &mut Context<Self>) {
        let (cfg, notch_state, avoid_stage, blackhole_count) = {
            let runtime = cx.global::<AppRuntime>();
            let state = runtime.state();
            (
                state.config().clone(),
                state.notch_state(),
                state.avoid_stage(),
                state.blackhole_count(),
            )
        };
        #[cfg(debug_assertions)]
        let debug_override = cx.global::<AppRuntime>().state().debug_notch_override();

        self.apply_state_event(StateEvent::ConfigChanged(cfg), cx);
        self.apply_state_event(StateEvent::AvoidStageChanged(avoid_stage), cx);
        self.apply_state_event(StateEvent::NotchStateChanged(notch_state), cx);
        self.blackhole_count = blackhole_count;
        #[cfg(debug_assertions)]
        {
            self.debug_override = debug_override;
        }
        self.sync_services_from_runtime(cx);
        self.last_frame_at = Instant::now();
    }

    fn sync_services_from_runtime(&mut self, cx: &mut Context<Self>) {
        let (next_media_ctrl, next_lyric_ctrl, next_sticky_svc, next_notch_state) = {
            let runtime = cx.global::<AppRuntime>();
            (
                runtime.media_controller(),
                runtime.lyric_controller(),
                runtime.sticky_note_service(),
                runtime.state().notch_state(),
            )
        };
        match (self.media_controller.is_some(), next_media_ctrl) {
            (false, Some(ctrl)) => {
                self.live_media = ctrl.state();
                self.notch_state = next_notch_state;
                if self.config.features().media_lyrics() {
                    self.cover_cache.sync_async(&self.live_media, cx);
                }
                self.cached_media.invalidate();
                self._media_task = Self::spawn_media_listener(ctrl.clone(), cx);
                self.media_controller = Some(ctrl);
            }
            (true, None) => {
                self.media_controller = None;
                self._media_task = Task::ready(());
                self.live_media = MediaSessionState::NoSession;
                self.cover_cache.clear(cx);
                self.cached_media.clear();
            }
            _ => {}
        }
        match (self.lyric_controller.is_some(), next_lyric_ctrl) {
            (false, Some(ctrl)) => {
                if self.config.features().media_lyrics() {
                    self.live_lyrics = ctrl.state();
                }
                self.cached_media.invalidate();
                self._lyric_task = Self::spawn_lyric_listener(ctrl.clone(), cx);
                self.lyric_controller = Some(ctrl);
            }
            (true, None) => {
                self.lyric_controller = None;
                self._lyric_task = Task::ready(());
                self.live_lyrics = TrackLyricsState::Idle;
                self.cached_media.invalidate();
            }
            _ => {}
        }
        let sticky_added = self.sticky_note_service.is_none() && next_sticky_svc.is_some();
        let sticky_removed = self.sticky_note_service.is_some() && next_sticky_svc.is_none();
        self.sticky_note_service = next_sticky_svc;
        if sticky_removed {
            self._sticky_note_task = None;
            self.sticky_note.set_active(None);
            self.sticky_note.stop_timer();
        } else if sticky_added && self.config.features().sticky_note() {
            self.refresh_sticky_note_async(cx);
        }
    }

    pub(super) fn clear_pin_feedback(&mut self) {
        self.pin_feedback.clear();
        self.last_frame_at = Instant::now();
    }

    pub(super) fn pet_timer_tick(&mut self, cx: &mut Context<Self>) -> bool {
        self.pet.on_timer_tick(cx)
    }

    pub(super) fn apply_active_agent(
        &mut self,
        next: Option<agent_status::ActiveAgentView>,
        cx: &mut Context<Self>,
    ) {
        let effective_next = self
            .config
            .features()
            .agent_status()
            .then_some(next)
            .flatten();
        let mood = effective_next
            .as_ref()
            .map(agent_status::ActiveAgentView::state);
        self.agent.set_active(effective_next, cx);
        let _ = self.pet.set_agent_state(mood, cx);
        self.last_frame_at = Instant::now();
    }

    pub(super) fn toggle_agent_pulse(&mut self) -> bool {
        self.agent.toggle_pulse()
    }

    /// Returns `true` when the notch is completely off-screen or hidden so background
    /// telemetry, agent, lyrics, and clock updates can skip redundant GPUI repaints.
    pub(super) fn is_visually_hidden(&self) -> bool {
        self.notch_state == NotchState::Hidden
            || matches!(
                self.avoid_stage,
                NotchAvoidStage::FullscreenHidden | NotchAvoidStage::GhostRetracted
            )
    }

    pub(super) fn sticky_note_tick(&mut self) -> bool {
        if self.is_visually_hidden()
            || self.avoid_stage == NotchAvoidStage::HoverExpanded
            || !self.config.features().sticky_note()
            || !self.spring.is_settled()
        {
            self.sticky_note.stop_timer();
            return false;
        }
        self.sticky_note.on_timer_tick()
    }

    pub(super) fn apply_telemetry_snapshot(
        &mut self,
        snapshot: Option<TelemetrySnapshot>,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut changed = false;
        if let Some(next) = snapshot {
            if self.telemetry_snapshot != next {
                self.telemetry_snapshot = next;
                if self.config.idle_mode() == core_state::IdleMode::SystemBar
                    && self.notch_state == NotchState::Idle
                {
                    changed = true;
                }
            }
            if self.pet.set_telemetry(next, cx) {
                changed = true;
            }
        }
        changed
    }
}
