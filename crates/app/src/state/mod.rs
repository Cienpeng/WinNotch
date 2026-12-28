mod agent;
mod commands;
mod metrics;
mod services;
mod windows;

pub(crate) use agent::AgentRuntime;
pub(crate) use commands::hotkey_bindings_for;
pub(crate) use windows::WindowSlot;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use agent_status::{ActiveAgentView, AgentEvent, AgentServer};
use blackhole::BlackholeService;
use clipboard::ClipboardService;
use core_state::{
    AppConfig, AppState, EventBus, NotchAvoidStage, ShortcutsConfig, SidebarTab, StateEvent,
};
use gpui_kit::{AnyWindowHandle, Global, Task};
use launcher::LauncherService;
use lyrics::LyricController;
use media_smtc::{MediaController as _, MediaSessionState, SmtcController};
use plugins_db::PluginsDb;
use sticker_board::StickerBoardService;
use sticky_note::StickyNoteService;
use tokio::sync::watch;
use win_platform::{
    ClipboardWatcherGuard, EverythingClient, GlobalHotkeyHandle, HotkeyBindings, MonitorInfo,
    PhysicalRect, PinWindowGuard, PinWindowHandle, PlatformWindowHandle, TelemetryReceiver,
    TelemetryService,
};

use crate::theme::IDLE_MINIMAL_SIZE;
use crate::tray::TrayController;
use crate::ui::clipboard_detail_window::ClipboardDetailWindow;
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
    /// `(target_shortcuts, rollback_shortcuts)` applied on config reset; rolls back config on OS conflict.
    pub(crate) apply_shortcuts: Option<(ShortcutsConfig, ShortcutsConfig)>,
    pub(crate) clipboard_limits: Option<(usize, u64)>,
    pub(crate) hide_launcher: bool,
    pub(crate) destroy_launcher: bool,
    pub(crate) hide_sidebar: bool,
    pub(crate) destroy_sidebar: bool,
    pub(crate) close_all_stickers: bool,
    pub(crate) ensure_media_service: bool,
    pub(crate) stop_media_service: bool,
    pub(crate) ensure_blackhole_service: bool,
    pub(crate) stop_blackhole_service: bool,
    pub(crate) ensure_clipboard_service: bool,
    pub(crate) stop_clipboard_service: bool,
    pub(crate) ensure_sticky_note_service: bool,
    pub(crate) stop_sticky_note_service: bool,
    pub(crate) ensure_sticker_board_service: bool,
    pub(crate) stop_sticker_board_service: bool,
    pub(crate) ensure_launcher_service: bool,
    pub(crate) stop_launcher_service: bool,
    pub(crate) ensure_pin_service: bool,
    pub(crate) stop_pin_service: bool,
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
    ToggleSidebarTab(SidebarTab),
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
    OpenClipboardDetail(String),
    CloseClipboardDetail,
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
    InspectFileLocks(Vec<PathBuf>),
    OpenStickerWindow(String),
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
    pub(super) blackhole_service: Option<BlackholeService>,
    pub(super) clipboard_service: Option<ClipboardService>,
    pub(super) plugins_db: Option<PluginsDb>,
    pub(super) sticky_note_service: Option<StickyNoteService>,
    pub(super) sticker_board_service: Option<StickerBoardService>,
    pub(super) launcher_service: Option<LauncherService>,
    pub(super) launcher_apps_indexed: bool,
    pub(super) everything_client: Option<EverythingClient>,
    pub(super) clipboard_watcher_guard: Option<ClipboardWatcherGuard>,
    pub(super) telemetry_service: TelemetryService,
    pub(super) agent_runtime: AgentRuntime,
    pub(super) hotkey_guard: Option<Arc<GlobalHotkeyHandle>>,
    pub(super) pin_window_handle: Option<PinWindowHandle>,
    pub(super) pin_window_guard: Option<PinWindowGuard>,
    pub(super) last_lyric_request: Option<(String, u64)>,
    pub(super) live_media: MediaSessionState,
    pub(super) notch_window: Option<AnyWindowHandle>,
    pub(super) notch_platform_handle: Option<PlatformWindowHandle>,
    pub(super) sidebar_slot: WindowSlot<SidebarView>,
    pub(super) last_sidebar_tab: Option<SidebarTab>,
    pub(super) launcher_slot: WindowSlot<LauncherView>,
    pub(super) settings_slot: WindowSlot<SettingsWindow>,
    pub(super) clipboard_detail_slot: WindowSlot<ClipboardDetailWindow>,
    pub(super) tray_menu_slot: WindowSlot<TrayMenuView>,
    pub(super) tray_menu_open: bool,
    pub(super) tray_menu_last_hidden: Option<Instant>,
    pub(super) sticker_windows: HashMap<String, AnyWindowHandle>,
    pub(super) opening_stickers: HashSet<String>,
    pub(super) notch_monitor: Option<MonitorInfo>,
    pub(super) notch_window_rect: Option<PhysicalRect>,
    pub(super) notch_hit_rect: Option<PhysicalRect>,
    pub(super) last_notch_hit_logical: Option<(f32, f32)>,
    pub(super) last_notch_scale_factor: f32,
    notch_anchor_size: (f32, f32),
    pub(super) pending_config_save: Option<AppConfig>,
    pub(super) config_save_gen: u64,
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
        plugins_db: Option<PluginsDb>,
        sticky_note_service: Option<StickyNoteService>,
        sticker_board_service: Option<StickerBoardService>,
        launcher_service: Option<LauncherService>,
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
            let fp = snapshot.track_fingerprint().to_owned();
            lyric_ctrl.request_track(fp.clone(), build_track_query(snapshot));
            last_lyric_request = Some((fp, snapshot.duration_ms()));
        }
        let launcher_apps_indexed = state.config().features().launcher() && launcher_service.is_some();
        Self {
            state,
            event_bus,
            tray: Some(tray),
            media_controller,
            lyric_controller,
            blackhole_service,
            clipboard_service,
            plugins_db,
            sticky_note_service,
            sticker_board_service,
            launcher_service,
            launcher_apps_indexed,
            everything_client,
            clipboard_watcher_guard,
            telemetry_service,
            agent_runtime,
            hotkey_guard: hotkey_guard.map(Arc::new),
            pin_window_handle,
            pin_window_guard,
            last_lyric_request,
            live_media,
            notch_window: None,
            notch_platform_handle: None,
            sidebar_slot: WindowSlot::new(),
            last_sidebar_tab: None,
            launcher_slot: WindowSlot::new(),
            settings_slot: WindowSlot::new(),
            clipboard_detail_slot: WindowSlot::new(),
            tray_menu_slot: WindowSlot::new(),
            tray_menu_open: false,
            tray_menu_last_hidden: None,
            sticker_windows: HashMap::new(),
            opening_stickers: HashSet::new(),
            notch_monitor: None,
            notch_window_rect: None,
            notch_hit_rect: None,
            last_notch_hit_logical: None,
            last_notch_scale_factor: 1.0,
            notch_anchor_size: IDLE_MINIMAL_SIZE,
            pending_config_save: None,
            config_save_gen: 0,
            config_save_task: None,
            quitting: false,
        }
    }

    /// Returns a read-only reference to the current [`AppState`].
    pub(crate) fn state(&self) -> &AppState {
        &self.state
    }

    /// Updates sidebar open visibility in `AppState` and broadcasts `SidebarVisibilityChanged`.
    pub(crate) fn set_sidebar_open_state(&mut self, open: bool) -> bool {
        if !self.state.set_sidebar_open(open) {
            return false;
        }
        self.event_bus
            .publish_event(StateEvent::SidebarVisibilityChanged(open));
        true
    }

    /// Returns a cloned handle to the shared [`EventBus`].
    pub(crate) fn event_bus(&self) -> EventBus {
        self.event_bus.clone()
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

    /// Prepares an Agent server sync, returning `(old_server_to_stop, port_to_start, next_expiry)`
    /// so blocking socket bind/join can execute off the UI thread.
    pub(crate) fn prepare_agent_server_sync(
        &mut self,
        enabled: bool,
    ) -> (Option<AgentServer>, Option<u16>, Option<Instant>) {
        let cfg = *self.state.config().agent();
        self.agent_runtime.prepare_sync(enabled, &cfg)
    }

    /// Installs a newly started loopback Agent HTTP server if `agent_status` is still enabled
    /// on the matching port; otherwise returns it so the caller can stop it off-thread.
    pub(crate) fn install_agent_server(
        &mut self,
        server: AgentServer,
    ) -> Result<(), AgentServer> {
        let expected_enabled = !self.quitting && self.state.config().features().agent_status();
        let expected_port = self.state.config().agent().port();
        if !expected_enabled || server.port() != expected_port {
            return Err(server);
        }
        if let Some(old) = self.agent_runtime.replace_server(server) {
            return Err(old);
        }
        Ok(())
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

    /// Returns the latest live SMTC session state.
    pub(crate) fn live_media(&self) -> &MediaSessionState {
        &self.live_media
    }

    /// Records the latest config snapshot awaiting debounced persistence and returns its generation.
    pub(crate) fn begin_config_save(&mut self, cfg: AppConfig) -> u64 {
        self.config_save_gen = self.config_save_gen.wrapping_add(1);
        self.pending_config_save = Some(cfg);
        self.config_save_gen
    }

    /// Stores the active debounce task when it still matches the latest save generation.
    pub(crate) fn set_config_save_task(&mut self, generation: u64, task: Task<()>) {
        if self.config_save_gen == generation {
            self.config_save_task = Some(task);
        }
    }

    /// Clones the pending config snapshot if `generation` is still current.
    pub(crate) fn pending_config_save_if_gen(&self, generation: u64) -> Option<AppConfig> {
        (self.config_save_gen == generation)
            .then(|| self.pending_config_save.clone())
            .flatten()
    }

    /// Clears staged config state once the matching background write has completed.
    pub(crate) fn finish_config_save(&mut self, generation: u64) {
        if self.config_save_gen == generation {
            self.pending_config_save = None;
            self.config_save_task = None;
        }
    }

    /// Returns `true` once quit has been requested.
    pub(crate) fn is_quitting(&self) -> bool {
        self.quitting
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
