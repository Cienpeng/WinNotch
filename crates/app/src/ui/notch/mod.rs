mod agent_view;
mod controls;
mod cover;
mod drop_hub;
mod drop_hub_actions;
mod drop_hub_view;
mod idle_view;
mod layout;
mod listeners;
mod lyrics_view;
mod marquee;
mod media_model;
mod pet_state;
mod pin_feedback_view;
mod shape;
mod spectrum;
mod sticky_note_view;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use core_state::{AppCommand, AppConfig, EventBus, NotchAvoidStage, NotchState, StateEvent};
use gpui_kit::{
    AsyncApp, BorrowAppContext as _, Context, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Task, Window, div,
};
use lyrics::{LyricController, TrackLyricsState};
use media_smtc::{MediaController as _, MediaSessionState, SmtcController};
use win_platform::TelemetrySnapshot;

use crate::state::AppRuntime;
use crate::theme::{
    IDLE_MINIMAL_SIZE, MEDIA_FIXED_WIDTH, NOTCH_SHAPE_PARAMS, media_text_box_width,
    media_text_box_width_for_inner, scaled, scaled_size, window_px,
};

use agent_view::AgentNotchState;
use controls::MediaControlHandlers;
use cover::CoverImageCache;
use drop_hub::{DropHubNotchState, has_any_drop_hub_feature, visible_drop_targets};
use layout::{
    EffectiveNotchState, HitSyncKey, content_fade_opacity, hit_and_anchor_metrics,
    is_spectrum_animating, render_notch_body, resolve_effective_state, send_command,
    target_geometry,
};
#[cfg(debug_assertions)]
use lyrics_view::MockPlaybackState;
use marquee::LyricMarqueeState;
use media_model::CachedMediaDisplay;
#[cfg(debug_assertions)]
use media_model::LyricRenderDiagTracker;
use pet_state::PetNotchState;
use pin_feedback_view::PinNotchState;
use shape::{NotchShapeCache, NotchShapeInput, NotchSpring, render_notch_shape};
use sticky_note::StickyNoteService;
use sticky_note_view::{StickyNoteNotchState, StickyUpdateParams, sticky_note_text_box_width};

/// Target frame interval for settled spectrum / marquee animations (60 FPS on high-refresh displays).
const SPECTRUM_FRAME_INTERVAL: Duration = Duration::from_micros(16_667);

/// Top-center concave notch view orchestrating state transitions, spring morphing,
/// live SMTC session updates, and real-time `NotchHitRect` synchronization.
pub(crate) struct NotchView {
    event_bus: EventBus,
    config: AppConfig,
    notch_state: NotchState,
    #[cfg(debug_assertions)]
    debug_override: Option<NotchState>,
    avoid_stage: NotchAvoidStage,
    spring: NotchSpring,
    shape_cache: Rc<RefCell<NotchShapeCache>>,
    started_at: Instant,
    last_frame_at: Instant,
    last_anim_tick_at: Option<Instant>,
    cached_hhmm: (u8, u8),
    media_controller: Option<SmtcController>,
    live_media: MediaSessionState,
    lyric_controller: Option<LyricController>,
    live_lyrics: TrackLyricsState,
    cover_cache: CoverImageCache,
    cached_media: CachedMediaDisplay,
    #[cfg(debug_assertions)]
    mock_media: MockPlaybackState,
    #[cfg(debug_assertions)]
    lyric_diag: LyricRenderDiagTracker,
    marquee: LyricMarqueeState,
    blackhole_count: usize,
    drop_hub: DropHubNotchState,
    pin_feedback: PinNotchState,
    agent: AgentNotchState,
    sticky_note_service: Option<StickyNoteService>,
    sticky_note: StickyNoteNotchState,
    pet: PetNotchState,
    telemetry_snapshot: TelemetrySnapshot,
    last_synced_hit: Option<HitSyncKey>,
    _event_task: Task<()>,
    _media_task: Task<()>,
    _lyric_task: Task<()>,
    _telemetry_task: Task<()>,
    _agent_task: Task<()>,
    _anim_frame_task: Option<Task<()>>,
    _sticky_note_task: Option<Task<()>>,
    _clock_ticker_task: Task<()>,
}

impl NotchView {
    /// Initializes `NotchView` from `AppRuntime` and starts its event, SMTC, and clock tasks.
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let (
            config,
            notch_state,
            avoid_stage,
            event_bus,
            media_controller,
            live_media,
            lyric_controller,
            blackhole_count,
            sticky_note_service,
            telemetry_rx,
            agent_rx,
        ) = {
            let runtime = cx.global::<AppRuntime>();
            (
                runtime.state().config().clone(),
                runtime.state().notch_state(),
                runtime.state().avoid_stage(),
                runtime.event_bus(),
                runtime.media_controller(),
                runtime.live_media().clone(),
                runtime.lyric_controller(),
                runtime.state().blackhole_count(),
                runtime.sticky_note_service(),
                runtime.telemetry_receiver(),
                runtime.agent_receiver(),
            )
        };
        #[cfg(debug_assertions)]
        let debug_override = cx.global::<AppRuntime>().state().debug_notch_override();
        let mut cover_cache = CoverImageCache::default();
        if config.features().media_lyrics() {
            cover_cache.sync_async(&live_media, cx);
        }

        let media_task = match media_controller.clone() {
            Some(controller) => Self::spawn_media_listener(controller, cx),
            None => Task::ready(()),
        };
        let (live_lyrics, lyric_task) = match lyric_controller.clone() {
            Some(controller) => (
                controller.state(),
                Self::spawn_lyric_listener(controller, cx),
            ),
            None => (TrackLyricsState::Idle, Task::ready(())),
        };

        let initial_telemetry = telemetry_rx.current().unwrap_or_default();
        let telemetry_task = Self::spawn_telemetry_listener(telemetry_rx, cx);
        let initial_agent = agent_rx.borrow().clone();
        let agent_task = Self::spawn_agent_listener(agent_rx, cx);
        let pet_enabled = config.features().pet();
        let mut pet = PetNotchState::new(pet_enabled);
        let _ = pet.set_music_playing(notch_state == NotchState::MediaPlaying, cx);
        let _ = pet.set_telemetry(initial_telemetry, cx);
        if config.features().agent_status() {
            let _ = pet.set_agent_state(initial_agent.as_ref().map(|a| a.state()), cx);
        }

        let ui_scale = config.ui_scale_factor();
        let init_size = scaled_size(IDLE_MINIMAL_SIZE, ui_scale);
        let now = Instant::now();
        let mut view = Self {
            _event_task: Self::spawn_event_listener(event_bus.clone(), cx),
            _media_task: media_task,
            _lyric_task: lyric_task,
            _telemetry_task: telemetry_task,
            _agent_task: agent_task,
            _anim_frame_task: None,
            _sticky_note_task: None,
            _clock_ticker_task: Self::spawn_clock_ticker(cx),
            event_bus,
            config,
            notch_state,
            #[cfg(debug_assertions)]
            debug_override,
            avoid_stage,
            spring: NotchSpring::new(init_size.0, init_size.1),
            shape_cache: Rc::new(RefCell::new(NotchShapeCache::default())),
            started_at: now,
            last_frame_at: now,
            last_anim_tick_at: None,
            cached_hhmm: win_platform::local_clock_hhmm(),
            media_controller,
            live_media,
            lyric_controller,
            live_lyrics,
            cover_cache,
            cached_media: CachedMediaDisplay::default(),
            #[cfg(debug_assertions)]
            mock_media: MockPlaybackState::default(),
            #[cfg(debug_assertions)]
            lyric_diag: LyricRenderDiagTracker::default(),
            marquee: LyricMarqueeState::default(),
            blackhole_count,
            drop_hub: DropHubNotchState::default(),
            pin_feedback: PinNotchState::default(),
            agent: AgentNotchState::new(initial_agent),
            sticky_note_service,
            sticky_note: StickyNoteNotchState::new(None),
            pet,
            telemetry_snapshot: initial_telemetry,
            last_synced_hit: None,
        };
        if view.config.features().sticky_note() {
            view.refresh_sticky_note_async(cx);
        }
        view
    }

    fn refresh_sticky_note_async(&mut self, cx: &mut Context<Self>) {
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

    fn trigger_pet_pat(&mut self, cx: &mut Context<Self>) {
        if self.pet.trigger_pet(cx) {
            cx.notify();
        }
    }

    fn schedule_paced_frame(&mut self, now: Instant, cx: &mut Context<Self>) {
        if self._anim_frame_task.is_some() {
            return;
        }
        let delay = match self.last_anim_tick_at {
            Some(prev) => {
                let target = prev + SPECTRUM_FRAME_INTERVAL;
                target.saturating_duration_since(now)
            }
            None => SPECTRUM_FRAME_INTERVAL,
        };
        let sleep_for = delay.max(Duration::from_millis(1));
        self._anim_frame_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            cx.background_executor().timer(sleep_for).await;
            let _ = this.update(cx, |view, cx| {
                view._anim_frame_task = None;
                view.last_anim_tick_at = Some(Instant::now());
                cx.notify();
            });
        }));
    }

    fn sync_hit_rect_if_needed(
        &mut self,
        effective: EffectiveNotchState,
        media_width: f32,
        hit_top_size: (f32, f32),
        ui_scale: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let (hit_logical, anchor) = hit_and_anchor_metrics(
            effective,
            if self.config.features().media_lyrics() || self.notch_state == NotchState::Hidden {
                self.notch_state
            } else {
                NotchState::Idle
            },
            self.config.idle_mode(),
            media_width,
            hit_top_size,
            ui_scale,
        );
        let scale = window.scale_factor();
        let key = HitSyncKey::from_metrics(hit_logical, anchor, scale);
        if self.last_synced_hit == Some(key) {
            return;
        }
        self.last_synced_hit = Some(key);
        cx.update_global::<AppRuntime, _>(|runtime, _| {
            runtime.sync_notch_hit_metrics(hit_logical, anchor, scale);
        });
    }

    fn media_handlers(&self, cx: &mut Context<Self>) -> MediaControlHandlers {
        let sidebar_bus = self.event_bus.clone();
        MediaControlHandlers {
            on_prev: Box::new(cx.listener(|v, _, _, _cx| {
                #[cfg(debug_assertions)]
                if v.debug_override.is_some() {
                    v.mock_media.step_prev();
                    _cx.notify();
                    return;
                }
                if let Some(ctrl) = &v.media_controller
                    && let Err(err) = ctrl.prev()
                {
                    tracing::warn!(?err, "SMTC prev command failed");
                }
            })),
            on_toggle_play: Box::new(cx.listener(|v, _, _, _cx| {
                #[cfg(debug_assertions)]
                if v.debug_override.is_some() {
                    match v.notch_state {
                        NotchState::MediaExpanded => {
                            v.mock_media.expanded_playing = !v.mock_media.expanded_playing;
                            _cx.notify();
                        }
                        NotchState::MediaPlaying => send_command(
                            &v.event_bus,
                            AppCommand::SetDebugNotchOverride(Some(NotchState::MediaPaused)),
                        ),
                        NotchState::MediaPaused => send_command(
                            &v.event_bus,
                            AppCommand::SetDebugNotchOverride(Some(NotchState::MediaPlaying)),
                        ),
                        _ => {}
                    }
                    return;
                }
                if let Some(ctrl) = &v.media_controller
                    && let Err(err) = ctrl.play_pause()
                {
                    tracing::warn!(?err, "SMTC play_pause command failed");
                }
            })),
            on_next: Box::new(cx.listener(|v, _, _, _cx| {
                #[cfg(debug_assertions)]
                if v.debug_override.is_some() {
                    v.mock_media.step_next();
                    _cx.notify();
                    return;
                }
                if let Some(ctrl) = &v.media_controller
                    && let Err(err) = ctrl.next()
                {
                    tracing::warn!(?err, "SMTC next command failed");
                }
            })),
            on_toggle_sidebar: Box::new(move |_, _, _| {
                send_command(&sidebar_bus, AppCommand::ToggleSidebar);
            }),
        }
    }
}

impl Render for NotchView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let dt = now
            .saturating_duration_since(self.last_frame_at)
            .as_secs_f32();
        self.last_frame_at = now;

        let ui_scale = self.config.ui_scale_factor();
        let show_blackhole_badge = self.config.features().blackhole();
        let media_enabled = self.config.features().media_lyrics();
        let pet_enabled = self.config.features().pet();
        let agent_enabled = self.config.features().agent_status();
        let has_active_agent = agent_enabled && self.agent.active().is_some();
        let sticky_enabled = self.config.features().sticky_note();
        let has_sticky_note = sticky_enabled && self.sticky_note.active().is_some();
        let show_pet_in_music = pet_enabled && self.config.pet().show_in_music();
        let needs_hover_actions = self.notch_state == NotchState::Idle
            && self.avoid_stage == NotchAvoidStage::HoverExpanded;
        let hover_actions = if needs_hover_actions {
            self.config.effective_hover_actions()
        } else {
            Vec::new()
        };

        #[cfg(debug_assertions)]
        let expanded_playing = self.mock_media.expanded_playing;
        #[cfg(not(debug_assertions))]
        let expanded_playing = true;
        let gated_notch_state = if media_enabled || self.notch_state == NotchState::Hidden {
            self.notch_state
        } else {
            NotchState::Idle
        };
        let pin_enabled = self.config.features().pin_window();
        let drop_targets =
            visible_drop_targets(self.config.features(), self.drop_hub.dragged_paths());
        let drop_hub_active =
            has_any_drop_hub_feature(self.config.features()) && self.drop_hub.drag_active();
        let effective = resolve_effective_state(
            gated_notch_state,
            self.config.idle_mode(),
            self.avoid_stage,
            expanded_playing,
            drop_hub_active,
            drop_targets.len(),
            pet_enabled,
            self.drop_hub.toast().is_some(),
            pin_enabled && self.pin_feedback.is_active(),
            !hover_actions.is_empty(),
            has_active_agent,
            has_sticky_note,
        );
        self.agent
            .sync_pulse_timer(effective == EffectiveNotchState::IdleAgentStatus, cx);

        let is_media_visible = matches!(
            effective,
            EffectiveNotchState::MediaPlaying
                | EffectiveNotchState::MediaPaused
                | EffectiveNotchState::MediaExpanded { .. }
        );
        let pet_visible = pet_enabled
            && matches!(
                effective,
                EffectiveNotchState::IdleMinimal
                    | EffectiveNotchState::IdleSystemBar
                    | EffectiveNotchState::IdleAgentStatus
                    | EffectiveNotchState::StickyNote
                    | EffectiveNotchState::DropHub { .. }
                    | EffectiveNotchState::MediaPlaying
                    | EffectiveNotchState::MediaPaused
            )
            && !(matches!(
                effective,
                EffectiveNotchState::MediaPlaying | EffectiveNotchState::MediaPaused
            ) && !show_pet_in_music);
        self.pet
            .set_music_playing(effective == EffectiveNotchState::MediaPlaying, cx);
        self.pet
            .sync_enabled_and_visibility(pet_enabled, pet_visible, cx);

        #[cfg(debug_assertions)]
        if is_media_visible
            && self.debug_override.is_none()
            && media_enabled
            && let MediaSessionState::Active(snapshot) = &self.live_media
        {
            self.lyric_diag.maybe_log(snapshot, &self.live_lyrics, now);
        }

        let media_width = scaled(MEDIA_FIXED_WIDTH, ui_scale);
        let (target_w, target_h) =
            target_geometry(effective, media_width, hover_actions.len(), ui_scale);
        self.spring.set_target(target_w, target_h);
        self.spring.step(dt);

        let (w, h) = (self.spring.width(), self.spring.height());
        let shape_input = NotchShapeInput {
            body_width: w,
            height: h,
            ui_scale,
            params: NOTCH_SHAPE_PARAMS,
        };
        let resolved = shape_input.resolved_geometry(window.viewport_size().width.as_f32());
        let hit_size = resolved.map_or((0.0, 0.0), |g| (g.hit_width(), g.height));
        self.sync_hit_rect_if_needed(effective, media_width, hit_size, ui_scale, window, cx);

        let marquee_playing = effective == EffectiveNotchState::MediaPlaying;
        let marquee_frame = if is_media_visible {
            let active_media = self.cached_media.get_or_update(
                media_enabled,
                &self.live_media,
                &self.live_lyrics,
                self.cover_cache.current(),
                #[cfg(debug_assertions)]
                self.debug_override.is_some(),
                #[cfg(debug_assertions)]
                &self.mock_media,
                now,
            );
            let box_w = match resolved {
                Some(geom)
                    if self.spring.is_settled()
                        && matches!(
                            effective,
                            EffectiveNotchState::MediaPlaying | EffectiveNotchState::MediaPaused
                        ) =>
                {
                    let inner_w = (geom.top_width - 2.0 * geom.content_pad_x).max(0.0);
                    media_text_box_width_for_inner(inner_w, ui_scale)
                        .min(media_text_box_width(ui_scale))
                }
                _ => media_text_box_width(ui_scale),
            };
            self.marquee.update(
                &active_media.line_key,
                &active_media.primary_line,
                active_media.secondary_line.as_deref(),
                active_media.line_duration_ms,
                box_w,
                ui_scale,
                now,
                marquee_playing,
                window,
            )
        } else {
            self.marquee.clear();
            marquee::MarqueeFrame::default()
        };

        let sticky_hovered = self.avoid_stage == NotchAvoidStage::HoverExpanded;
        let sticky_box_w = {
            let inner_w = resolved.map_or(0.0, |geom| {
                (geom.top_width - 2.0 * geom.content_pad_x).max(0.0)
            });
            sticky_note_text_box_width(inner_w, pet_enabled, ui_scale)
        };
        let sticky_visible = sticky_enabled && effective == EffectiveNotchState::StickyNote;
        let sticky_frame = self.sticky_note.update_and_sync_timer(
            StickyUpdateParams {
                visible: sticky_visible,
                hovered: sticky_hovered,
                paused: !self.spring.is_settled(),
                box_w: sticky_box_w,
                ui_scale,
                now,
            },
            window,
            cx,
        );

        // Spring motion follows native vsync; spectrum / scrolling marquee pace at 60 FPS.
        // When pet replaces the spectrum, do NOT run 60 FPS updates for the pet (it uses its own 5 FPS timer).
        let spectrum_needs_60fps = is_spectrum_animating(effective)
            && !(effective == EffectiveNotchState::MediaPlaying && show_pet_in_music);
        if !self.spring.is_settled() {
            self._anim_frame_task = None;
            self.last_anim_tick_at = Some(now);
            window.request_animation_frame();
        } else if spectrum_needs_60fps || (marquee_playing && marquee_frame.needs_animation()) {
            self.schedule_paced_frame(now, cx);
        } else {
            self._anim_frame_task = None;
            self.last_anim_tick_at = None;
        }

        let phase_secs = now.saturating_duration_since(self.started_at).as_secs_f32();
        let mut root = Self::attach_drop_hub_root_handlers(
            div()
                .id("notch-root")
                .w_full()
                .h_full()
                .relative()
                .flex()
                .justify_center()
                .items_start()
                .child(render_notch_shape(shape_input, self.shape_cache.clone())),
            cx,
        );

        if let Some(geom) = resolved
            && let Some(content_opacity) = content_fade_opacity(geom.height, ui_scale)
        {
            let active_media_ref = if is_media_visible {
                Some(self.cached_media.current())
            } else {
                None
            };
            let pet_props = idle_view::PetSlotProps {
                enabled: pet_enabled,
                skin_id: self.config.pet().skin_id(),
                state: self.pet.current(),
            };
            let active_agent = agent_enabled
                .then(|| self.agent.active().cloned())
                .flatten();
            let entity = cx.entity();
            let hovered_drop_target = self.drop_hub.hovered_target();
            let drop_toast = self.drop_hub.toast().cloned();
            let pin_feedback = self.pin_feedback.active().cloned();
            let event_bus = self.event_bus.clone();
            let media_handlers = matches!(effective, EffectiveNotchState::MediaExpanded { .. })
                .then(|| self.media_handlers(cx));
            let slot_handlers = if matches!(effective, EffectiveNotchState::DropHub { .. }) {
                Self::build_drop_hub_slot_handlers(&drop_targets, cx)
            } else {
                drop_hub_actions::DropHubSlotHandlers::default()
            };
            if let Some(body) = render_notch_body(
                effective,
                self.cached_hhmm,
                self.telemetry_snapshot,
                self.blackhole_count,
                show_blackhole_badge,
                pet_props,
                show_pet_in_music,
                &hover_actions,
                &drop_targets,
                hovered_drop_target,
                drop_toast.as_ref(),
                pin_feedback.as_ref(),
                active_agent.as_ref(),
                self.agent.pulse_dim(),
                sticky_frame,
                active_media_ref,
                marquee_frame,
                phase_secs,
                ui_scale,
                &event_bus,
                || {
                    Box::new(move |_, _, cx| {
                        let entity = entity.clone();
                        cx.defer(move |app_cx| {
                            entity.update(app_cx, |view, cx| {
                                view.trigger_pet_pat(cx);
                            });
                        });
                    })
                },
                || {
                    media_handlers.unwrap_or_else(|| MediaControlHandlers {
                        on_prev: Box::new(|_, _, _| {}),
                        on_toggle_play: Box::new(|_, _, _| {}),
                        on_next: Box::new(|_, _, _| {}),
                        on_toggle_sidebar: Box::new(|_, _, _| {}),
                    })
                },
                slot_handlers,
            ) {
                root = root.child(
                    div()
                        .relative()
                        .flex_shrink_0()
                        .w(window_px(geom.top_width))
                        .h(window_px(geom.height))
                        .px(window_px(geom.content_pad_x))
                        .overflow_hidden()
                        .opacity(content_opacity)
                        .child(body),
                );
            }
        }

        root
    }
}
