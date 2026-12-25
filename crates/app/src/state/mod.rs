mod agent;
mod commands;
mod metrics;
mod services;

pub(crate) use agent::AgentRuntime;
pub(crate) use commands::hotkey_bindings_for;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use agent_status::{ActiveAgentView, AgentEvent};
use blackhole::BlackholeService;
use clipboard::ClipboardService;
use core_state::{AppConfig, AppState, EventBus, NotchAvoidStage, ShortcutsConfig, StateEvent};
use gpui_kit::{AnyWindowHandle, Entity, Global, Task};
use launcher::LauncherService;
use lyrics::LyricController;
use media_smtc::{MediaController as _, MediaSessionState, SmtcController};
use sticker_board::StickerBoardService;
use sticky_note::StickyNoteService;
use tokio::sync::watch;
use win_platform::{
    ClipboardWatcherGuard, DropTargetGuard, EverythingClient, GlobalHotkeyHandle, HotkeyBindings,
    MonitorInfo, PhysicalRect, PinWindowGuard, PinWindowHandle, PlatformWindowHandle,
    TelemetryReceiver, TelemetryService,
};

use crate::theme::IDLE_MINIMAL_SIZE;
use crate::tray::TrayController;
use crate::ui::launcher::LauncherView;
use crate::ui::settings::SettingsWindow;
use crate::ui::sidebar::SidebarView;
use crate::ui::tray_menu::TrayMenuView;
use metrics::{build_track_query, log_if_switched_to_idle};

/// Side effects emitted by config mutations to run outside GPUI `App` borrows.
#[derive(Default)]
pub(crate) struct ConfigSideEffects {
    pub(crate) save_config: Option<AppConfig>,
    pub(crate) sync_hotkeys: Option<HotkeyBindings>,
    pub(crate) apply_shortcuts: Option<ShortcutsConfig>,
    pub(crate) clipboard_limits: Option<(usize, u64)>,
    pub(crate) hide_launcher: bool,
    pub(crate) hide_sidebar: bool,
    pub(crate) close_all_stickers: bool,
    pub(crate) unpin_all_silent: bool,
    pub(crate) ensure_media_service: bool,
    pub(crate) ensure_blackhole_service: bool,
    pub(crate) ensure_clipboard_service: bool,
    pub(crate) ensure_launcher_service: bool,
    pub(crate) ensure_pin_service: bool,
    pub(crate) rescale_notch: bool,
    pub(crate) sync_dark_mode: Option<bool>,
    pub(crate) set_autostart: Option<bool>,
    pub(crate) sync_telemetry: Option<bool>,
    pub(crate) sync_agent_server: Option<bool>,
}

/// Outcome of applying an [`core_state::AppCommand`] to [`AppRuntime`].
pub(crate) enum CommandOutcome {
    None,
    ConfigEffects(Box<ConfigSideEffects>),
    LauncherVisibility(bool),
    ResizeLauncher(bool),
    TogglePinActiveWindow,
    UnpinAllWindows,
    SidebarVisibility(bool),
    SuspendHotkeys,
    ResumeHotkeys,
    ApplyShortcuts {
        shortcuts: ShortcutsConfig,
        is_reset: bool,
    },
    StartFileDrag(Vec<PathBuf>),
    DismissActiveAgent,
    OpenSettings,
    CloseSettings,
    ShowTrayMenu {
        x: i32,
        y: i32,
        from_left_click: bool,
    },
    HideTrayMenu,
    OpenDataDir,
    ClearLyricsCache,
    ClearBlackholeHistory,
    ClearClipboardHistory,
    ClearStickyNotes,
    ClearStickerBoard,
    UnpinActiveStickyNote,
    ToggleStickerWindow(String),
    CloseStickerWindow(String),
    CloseAllStickerWindows,
    Quit,
}

/// Application-wide GPUI global holding shared state, `EventBus`, tray handle, and window handles.
pub(crate) struct AppRuntime {
    pub(super) state: AppState,
    pub(super) event_bus: EventBus,
    pub(super) tray: Option<TrayController>,
    pub(super) media_controller: Option<SmtcController>,
    pub(super) lyric_controller: Option<LyricController>,
    blackhole_service: Option<BlackholeService>,
    clipboard_service: Option<ClipboardService>,
    sticky_note_service: Option<StickyNoteService>,
    sticker_board_service: Option<StickerBoardService>,
    launcher_service: LauncherService,
    launcher_apps_indexed: bool,
    everything_client: Option<EverythingClient>,
    pub(super) drop_target_guard: Option<DropTargetGuard>,
    pub(super) _clipboard_watcher_guard: Option<ClipboardWatcherGuard>,
    pub(super) telemetry_service: TelemetryService,
    pub(super) agent_runtime: AgentRuntime,
    pub(super) hotkey_guard: Option<Arc<GlobalHotkeyHandle>>,
    pin_window_handle: Option<PinWindowHandle>,
    pub(super) pin_window_guard: Option<PinWindowGuard>,
    pub(super) last_lyric_request: Option<(String, u64)>,
    pub(super) live_media: MediaSessionState,
    notch_window: Option<AnyWindowHandle>,
    sidebar_window: Option<AnyWindowHandle>,
    sidebar_view: Option<Entity<SidebarView>>,
    launcher_window: Option<AnyWindowHandle>,
    launcher_view: Option<Entity<LauncherView>>,
    settings_window: Option<AnyWindowHandle>,
    settings_view: Option<Entity<SettingsWindow>>,
    tray_menu_window: Option<AnyWindowHandle>,
    tray_menu_view: Option<Entity<TrayMenuView>>,
    tray_menu_open: bool,
    tray_menu_last_hidden: Option<Instant>,
    sticker_windows: HashMap<String, AnyWindowHandle>,
    notch_platform_handle: Option<PlatformWindowHandle>,
    sidebar_platform_handle: Option<PlatformWindowHandle>,
    launcher_platform_handle: Option<PlatformWindowHandle>,
    settings_platform_handle: Option<PlatformWindowHandle>,
    tray_menu_platform_handle: Option<PlatformWindowHandle>,
    pub(super) notch_monitor: Option<MonitorInfo>,
    pub(super) notch_window_rect: Option<PhysicalRect>,
    pub(super) notch_hit_rect: Option<PhysicalRect>,
    pub(super) last_notch_hit_logical: Option<(f32, f32)>,
    pub(super) last_notch_scale_factor: f32,
    notch_anchor_size: (f32, f32),
    pub(super) pending_config_save: Option<AppConfig>,
    pub(super) config_save_task: Option<Task<()>>,
    pub(super) quitting: bool,
}

impl Global for AppRuntime {}

impl AppRuntime {
    /// Creates a new `AppRuntime` with the initial state, event bus, tray controller, and services.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        state: AppState,
        event_bus: EventBus,
        tray: TrayController,
        media_controller: Option<SmtcController>,
        lyric_controller: Option<LyricController>,
        blackhole_service: Option<BlackholeService>,
        clipboard_service: Option<ClipboardService>,
        sticky_note_service: Option<StickyNoteService>,
        sticker_board_service: Option<StickerBoardService>,
        launcher_service: LauncherService,
        everything_client: Option<EverythingClient>,
        clipboard_watcher_guard: Option<ClipboardWatcherGuard>,
        telemetry_service: TelemetryService,
        agent_runtime: AgentRuntime,
        hotkey_guard: Option<GlobalHotkeyHandle>,
        pin_window_guard: Option<PinWindowGuard>,
        pin_window_handle: Option<PinWindowHandle>,
    ) -> Self {
        let live_media = media_controller
            .as_ref()
            .map_or(MediaSessionState::NoSession, |ctrl| ctrl.state());
        let mut last_lyric_request = None;
        if state.config().features().media_lyrics()
            && let (Some(lyric_ctrl), MediaSessionState::Active(snapshot)) =
                (&lyric_controller, &live_media)
        {
            let fp = snapshot.track_fingerprint();
            lyric_ctrl.request_track(fp.clone(), build_track_query(snapshot));
            last_lyric_request = Some((fp, snapshot.duration_ms()));
        }
        let launcher_apps_indexed = state.config().features().launcher();
        Self {
            state,
            event_bus,
            tray: Some(tray),
            media_controller,
            lyric_controller,
            blackhole_service,
            clipboard_service,
            sticky_note_service,
            sticker_board_service,
            launcher_service,
            launcher_apps_indexed,
            everything_client,
            drop_target_guard: None,
            _clipboard_watcher_guard: clipboard_watcher_guard,
            telemetry_service,
            agent_runtime,
            hotkey_guard: hotkey_guard.map(Arc::new),
            pin_window_handle,
            pin_window_guard,
            last_lyric_request,
            live_media,
            notch_window: None,
            sidebar_window: None,
            sidebar_view: None,
            launcher_window: None,
            launcher_view: None,
            settings_window: None,
            settings_view: None,
            tray_menu_window: None,
            tray_menu_view: None,
            tray_menu_open: false,
            tray_menu_last_hidden: None,
            sticker_windows: HashMap::new(),
            notch_platform_handle: None,
            sidebar_platform_handle: None,
            launcher_platform_handle: None,
            settings_platform_handle: None,
            tray_menu_platform_handle: None,
            notch_monitor: None,
            notch_window_rect: None,
            notch_hit_rect: None,
            last_notch_hit_logical: None,
            last_notch_scale_factor: 1.0,
            notch_anchor_size: IDLE_MINIMAL_SIZE,
            pending_config_save: None,
            config_save_task: None,
            quitting: false,
        }
    }

    /// Returns a read-only reference to the current [`AppState`].
    pub(crate) fn state(&self) -> &AppState {
        &self.state
    }

    /// Returns a cloned handle to the shared [`EventBus`].
    pub(crate) fn event_bus(&self) -> EventBus {
        self.event_bus.clone()
    }

    /// Returns a cloned launcher service handle.
    pub(crate) fn launcher_service(&self) -> LauncherService {
        self.launcher_service.clone()
    }

    /// Subscribes to lightweight system telemetry snapshots.
    pub(crate) fn telemetry_receiver(&self) -> TelemetryReceiver {
        self.telemetry_service.subscribe()
    }

    /// Starts or genuinely stops the background telemetry polling thread.
    pub(crate) fn sync_telemetry_enabled(&mut self, enabled: bool) {
        self.telemetry_service.set_enabled(enabled);
    }

    /// Subscribes to winning active-agent status snapshots.
    pub(crate) fn agent_receiver(&self) -> watch::Receiver<Option<ActiveAgentView>> {
        self.agent_runtime.subscribe()
    }

    /// Starts or stops the loopback Agent HTTP server and returns the next expiry deadline.
    pub(crate) fn sync_agent_server(&mut self, enabled: bool) -> Option<Instant> {
        let cfg = *self.state.config().agent();
        self.agent_runtime
            .sync_server(enabled, &cfg, &self.event_bus)
    }

    /// Applies an incoming [`AgentEvent`] and returns the next expiry deadline.
    pub(crate) fn apply_agent_event(&mut self, event: AgentEvent) -> Option<Instant> {
        if !self.state.config().features().agent_status() {
            return None;
        }
        self.agent_runtime.apply_event(event)
    }

    /// Dismisses the active agent notification and returns the next expiry deadline.
    pub(crate) fn dismiss_active_agent(&mut self) -> Option<Instant> {
        self.agent_runtime.dismiss_active()
    }

    /// Purges expired agent sessions and returns the next expiry deadline.
    pub(crate) fn prune_expired_agents(&mut self) -> Option<Instant> {
        self.agent_runtime.prune_expired()
    }

    /// Stores the active one-shot agent expiry timer task.
    pub(crate) fn set_agent_expiry_task(&mut self, task: Option<Task<()>>) {
        self.agent_runtime.set_expiry_task(task);
    }

    /// Synchronizes dynamic global hotkey enablement with the listener thread.
    pub(crate) fn sync_hotkeys(&self, bindings: HotkeyBindings) {
        if let Some(guard) = &self.hotkey_guard {
            guard.sync_bindings(bindings);
        }
    }

    /// Returns a cloned handle to the global hotkey listener thread, if active.
    pub(crate) fn hotkey_handle(&self) -> Option<Arc<GlobalHotkeyHandle>> {
        self.hotkey_guard.clone()
    }

    /// Temporarily suspends all global hotkeys during shortcut recording.
    pub(crate) fn suspend_hotkeys(&self) {
        if let Some(guard) = &self.hotkey_guard {
            guard.suspend();
        }
    }

    /// Resumes global hotkey registration using the latest shortcuts and feature toggles.
    pub(crate) fn resume_hotkeys(&self) {
        if let Some(guard) = &self.hotkey_guard {
            guard.resume();
        }
    }

    /// Stores the active single-instance `settings_win` handle and entity.
    pub(crate) fn set_settings_window(
        &mut self,
        handle: AnyWindowHandle,
        view: Entity<SettingsWindow>,
    ) {
        self.settings_window = Some(handle);
        self.settings_view = Some(view);
    }

    /// Stores the `settings_win` native handle wrapper.
    pub(crate) fn set_settings_platform_handle(&mut self, handle: PlatformWindowHandle) {
        self.settings_platform_handle = Some(handle);
    }

    /// Returns the `settings_win` native handle wrapper, if open.
    pub(crate) fn settings_platform_handle(&self) -> Option<PlatformWindowHandle> {
        self.settings_platform_handle
    }

    /// Returns the currently open `settings_win` GPUI handle and view entity, if any.
    pub(crate) fn settings_window(&self) -> Option<(AnyWindowHandle, Entity<SettingsWindow>)> {
        Some((self.settings_window?, self.settings_view.clone()?))
    }

    /// Clears and returns the tracked `settings_win` handle when closed/destroyed.
    pub(crate) fn take_settings_window(&mut self) -> Option<AnyWindowHandle> {
        self.resume_hotkeys();
        self.settings_platform_handle = None;
        self.settings_view = None;
        self.settings_window.take()
    }

    /// Stores the `tray_menu_win` GPUI handle and root `TrayMenuView` entity once opened.
    pub(crate) fn set_tray_menu_window(
        &mut self,
        handle: AnyWindowHandle,
        view: Entity<TrayMenuView>,
    ) {
        self.tray_menu_window = Some(handle);
        self.tray_menu_view = Some(view);
    }

    /// Stores the `tray_menu_win` native handle wrapper.
    pub(crate) fn set_tray_menu_platform_handle(&mut self, handle: PlatformWindowHandle) {
        self.tray_menu_platform_handle = Some(handle);
    }

    /// Returns the `tray_menu_win` native handle wrapper, if bound.
    pub(crate) fn tray_menu_platform_handle(&self) -> Option<PlatformWindowHandle> {
        self.tray_menu_platform_handle
    }

    /// Returns the tracked `tray_menu_win` handle and view entity, if any.
    pub(crate) fn tray_menu_window(&self) -> Option<(AnyWindowHandle, Entity<TrayMenuView>)> {
        Some((self.tray_menu_window?, self.tray_menu_view.clone()?))
    }

    /// Returns whether the custom tray popup menu is currently visible.
    pub(crate) fn is_tray_menu_open(&self) -> bool {
        self.tray_menu_open
    }

    /// Returns the timestamp when the custom tray popup menu was last hidden.
    pub(crate) fn tray_menu_last_hidden(&self) -> Option<Instant> {
        self.tray_menu_last_hidden
    }

    /// Updates custom tray popup visibility and optional hide timestamp.
    pub(crate) fn set_tray_menu_open(&mut self, open: bool, hidden_at: Option<Instant>) {
        self.tray_menu_open = open;
        if let Some(ts) = hidden_at {
            self.tray_menu_last_hidden = Some(ts);
        }
    }

    /// Stores the `launcher_win` GPUI handle and root `LauncherView` entity once opened.
    pub(crate) fn set_launcher_window(
        &mut self,
        handle: AnyWindowHandle,
        view: Entity<LauncherView>,
    ) {
        self.launcher_window = Some(handle);
        self.launcher_view = Some(view);
    }

    /// Stores the `launcher_win` native handle wrapper.
    pub(crate) fn set_launcher_platform_handle(&mut self, handle: PlatformWindowHandle) {
        self.launcher_platform_handle = Some(handle);
    }

    /// Returns the `launcher_win` native handle wrapper, if bound.
    pub(crate) fn launcher_platform_handle(&self) -> Option<PlatformWindowHandle> {
        self.launcher_platform_handle
    }

    /// Returns the tracked `launcher_win` handle and entity, if any.
    pub(crate) fn launcher_window(&self) -> Option<(AnyWindowHandle, Entity<LauncherView>)> {
        Some((self.launcher_window?, self.launcher_view.clone()?))
    }

    /// Stores the UI-thread OLE drop target guard so it is revoked cleanly on quit.
    pub(crate) fn set_drop_target_guard(&mut self, guard: DropTargetGuard) {
        self.drop_target_guard = Some(guard);
    }

    /// Returns the latest live SMTC session state.
    pub(crate) fn live_media(&self) -> &MediaSessionState {
        &self.live_media
    }

    /// Records the latest config snapshot awaiting debounced persistence.
    pub(crate) fn stage_config_save(&mut self, cfg: AppConfig, task: Task<()>) {
        self.pending_config_save = Some(cfg);
        self.config_save_task = Some(task);
    }

    /// Takes the latest staged config snapshot for background serialization.
    pub(crate) fn take_pending_config_save(&mut self) -> Option<AppConfig> {
        self.pending_config_save.take()
    }

    /// Clears the completed config save task handle.
    pub(crate) fn clear_config_save_task(&mut self) {
        self.config_save_task = None;
    }

    /// Returns `true` once quit has been requested.
    pub(crate) fn is_quitting(&self) -> bool {
        self.quitting
    }

    /// Stores the `notch_win` GPUI handle once opened.
    pub(crate) fn set_notch_window(&mut self, handle: AnyWindowHandle) {
        self.notch_window = Some(handle);
    }

    /// Stores the `notch_win` native handle wrapper.
    pub(crate) fn set_notch_platform_handle(&mut self, handle: PlatformWindowHandle) {
        self.notch_platform_handle = Some(handle);
    }

    /// Returns the `notch_win` native handle wrapper, if bound.
    pub(crate) fn notch_platform_handle(&self) -> Option<PlatformWindowHandle> {
        self.notch_platform_handle
    }

    /// Stores the `sidebar_win` GPUI handle and root `SidebarView` entity once opened.
    pub(crate) fn set_sidebar_window(
        &mut self,
        handle: AnyWindowHandle,
        view: Entity<SidebarView>,
    ) {
        self.sidebar_window = Some(handle);
        self.sidebar_view = Some(view);
    }

    /// Stores the `sidebar_win` native handle wrapper.
    pub(crate) fn set_sidebar_platform_handle(&mut self, handle: PlatformWindowHandle) {
        self.sidebar_platform_handle = Some(handle);
    }

    /// Returns the `sidebar_win` native handle wrapper, if bound.
    pub(crate) fn sidebar_platform_handle(&self) -> Option<PlatformWindowHandle> {
        self.sidebar_platform_handle
    }

    /// Returns the currently tracked `sidebar_win` handle and entity, if any.
    pub(crate) fn sidebar_window(&self) -> Option<(AnyWindowHandle, Entity<SidebarView>)> {
        Some((self.sidebar_window?, self.sidebar_view.clone()?))
    }

    /// Removes and returns the tracked `sidebar_win` handle and clears its native handle.
    pub(crate) fn take_sidebar_window(&mut self) -> Option<AnyWindowHandle> {
        self.sidebar_platform_handle = None;
        self.sidebar_view = None;
        self.sidebar_window.take()
    }

    /// Updates `NotchAvoidStage` and broadcasts `StateEvent::AvoidStageChanged` on change.
    pub(crate) fn update_avoid_stage(&mut self, stage: NotchAvoidStage) {
        if self.state.set_avoid_stage(stage) {
            self.event_bus
                .publish_event(StateEvent::AvoidStageChanged(stage));
        }
    }

    /// Updates cached monitor metadata for `notch_win`.
    pub(crate) fn set_notch_monitor(&mut self, monitor: MonitorInfo) {
        self.notch_monitor = Some(monitor);
        self.recompute_notch_hit_rect();
    }

    /// Updates cached physical bounding rectangle of `notch_win` and recomputes `NotchHitRect`.
    pub(crate) fn set_notch_window_rect(&mut self, rect: PhysicalRect) {
        self.notch_window_rect = Some(rect);
        self.recompute_notch_hit_rect();
    }

    /// Returns the latest physical window rectangle of `notch_win`, if measured.
    pub(crate) fn notch_window_rect(&self) -> Option<PhysicalRect> {
        self.notch_window_rect
    }

    /// Returns the latest physical `NotchHitRect` synchronized by `NotchView`.
    pub(crate) fn notch_hit_rect(&self) -> Option<PhysicalRect> {
        self.notch_hit_rect
    }

    /// Returns the logical resting anchor `(width, height)` used for GhostAvoid proximity.
    pub(crate) fn notch_anchor_size(&self) -> (f32, f32) {
        self.notch_anchor_size
    }

    /// Synchronizes real-time logical notch geometry into a physical `NotchHitRect`.
    pub(crate) fn sync_notch_hit_metrics(
        &mut self,
        hit_logical: (f32, f32),
        anchor_logical: (f32, f32),
        window_scale_factor: f32,
    ) {
        self.notch_anchor_size = anchor_logical;
        self.last_notch_hit_logical = Some(hit_logical);
        if window_scale_factor.is_finite() && window_scale_factor > 0.0 {
            self.last_notch_scale_factor = window_scale_factor;
        }
        self.recompute_notch_hit_rect();
    }
}
