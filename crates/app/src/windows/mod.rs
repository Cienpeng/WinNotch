mod agent_loop;
mod avoid_loop;
mod clipboard_detail_window;
mod clipboard_loop;
mod command_router;
mod common;
mod feature_sync;
mod launcher_window;
pub(crate) mod notch_window;
mod pin_actions;
mod services;
mod settings_window;
mod sidebar_window;
mod sticker_window;
mod tray_menu_window;

use anyhow::Result;
use core_state::{AppCommand, AppConfig, AppState, EventBus, NotchState};
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, AsyncApp, BorrowAppContext as _};
use media_smtc::{MediaController as _, SmtcController};
use win_platform::{HotkeyEvent, HotkeyReceiver};

use crate::state::{AgentRuntime, AppRuntime, hotkey_bindings_for};
use crate::tray::TrayController;

/// Applies light or dark GPUI Component theme globally across all windows.
pub(crate) fn apply_app_theme(dark_mode: bool, cx: &mut App) {
    let mode = if dark_mode {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);
}

/// Initializes `AppRuntime`, system tray, enabled background services, `notch_win`,
/// the foreground command router, and the conflict-avoidance loop.
pub(crate) fn bootstrap(cx: &mut App) -> Result<()> {
    crate::ui::sidebar::init_keybindings(cx);
    crate::ui::launcher::init_keybindings(cx);
    crate::ui::settings::init_keybindings(cx);
    crate::ui::clipboard_detail_window::init_keybindings(cx);
    crate::ui::sticker_window::init_keybindings(cx);
    crate::ui::tray_menu::init_keybindings(cx);

    let (event_bus, cmd_rx) = EventBus::new();
    let mut initial_config = match AppConfig::load_default() {
        Ok(cfg) => cfg,
        Err(err) => {
            tracing::warn!(?err, "failed to load config.toml; using defaults");
            AppConfig::default()
        }
    };
    apply_app_theme(initial_config.dark_mode(), cx);
    if let Ok(enabled) = win_platform::is_autostart_enabled() {
        initial_config.set_auto_start(enabled);
    }

    let mut initial_state = AppState::with_config(initial_config);
    let initial_features = *initial_state.config().features();

    let media_controller = initial_features
        .media_lyrics()
        .then(|| services::start_media_controller(initial_state.config().ignore_browser_sessions()))
        .flatten();
    let lyric_controller = initial_features
        .media_lyrics()
        .then(services::start_lyric_controller)
        .flatten();

    let blackhole_service = initial_features
        .blackhole()
        .then(services::open_blackhole_service)
        .flatten()
        .inspect(|service| match service.count() {
            Ok(count) => {
                initial_state.set_blackhole_count(count);
            }
            Err(err) => {
                tracing::warn!(?err, "failed to read initial blackhole count");
            }
        });

    let clipboard_service = initial_features
        .clipboard()
        .then(|| {
            services::open_clipboard_service(
                initial_features.clipboard_max_items(),
                initial_features.clipboard_image_cache_mb(),
            )
        })
        .flatten();
    let (clipboard_watcher_guard, clipboard_rx) = if initial_features.clipboard() {
        services::start_clipboard_watcher()
    } else {
        (None, None)
    };

    let (plugins_db, sticky_note_service, sticker_board_service) = services::open_plugins_services(
        initial_features.sticky_note(),
        initial_features.sticker_board(),
    );

    let launcher_service = initial_features
        .launcher()
        .then(launcher::LauncherService::new);
    let everything_client = initial_features
        .launcher()
        .then(services::start_everything_client)
        .flatten();

    let (pin_window_guard, pin_window_handle) = if initial_features.pin_window() {
        services::start_pin_window_service()
    } else {
        (None, None)
    };

    let telemetry_service =
        win_platform::TelemetryService::new(initial_state.config().needs_telemetry());
    let (agent_runtime, agent_rx) = AgentRuntime::new(
        initial_features.agent_status(),
        initial_state.config().agent(),
        &event_bus,
    );

    let initial_bindings = hotkey_bindings_for(initial_state.config().features());
    let initial_shortcuts = initial_state.config().shortcuts().clone();
    let (hotkey_guard, hotkey_rx) = match win_platform::register_global_hotkeys_with_shortcuts(
        initial_bindings,
        initial_shortcuts,
    ) {
        Ok((guard, rx)) => (Some(guard), Some(rx)),
        Err(err) => {
            tracing::warn!(?err, "failed to register global hotkey thread");
            (None, None)
        }
    };
    let tray = TrayController::new(event_bus.clone())?;

    let launcher_to_index = launcher_service.clone();
    cx.set_global(AppRuntime::new(
        initial_state,
        event_bus.clone(),
        tray,
        media_controller.clone(),
        lyric_controller,
        blackhole_service,
        clipboard_service,
        plugins_db,
        sticky_note_service,
        sticker_board_service,
        launcher_service,
        everything_client,
        clipboard_watcher_guard,
        telemetry_service,
        agent_runtime,
        hotkey_guard,
        pin_window_guard,
        pin_window_handle,
    ));

    if let Some(service) = launcher_to_index {
        cx.background_executor()
            .spawn(async move {
                match service.refresh_app_index() {
                    Ok(count) => tracing::info!(count, "[launcher] indexed Start Menu apps"),
                    Err(err) => tracing::warn!(?err, "[launcher] failed to index Start Menu apps"),
                }
            })
            .detach();
    }

    spawn_initial_windows(cx);
    command_router::spawn_command_loop(cmd_rx, cx);
    if let Some(rx) = clipboard_rx {
        clipboard_loop::spawn_clipboard_loop(rx, event_bus.clone(), cx);
    }
    if let Some(rx) = hotkey_rx {
        spawn_hotkey_loop(rx, event_bus, cx);
    }
    if let Some(controller) = media_controller {
        spawn_media_loop(controller, cx);
    }
    agent_loop::spawn_agent_loop(agent_rx, cx);
    avoid_loop::spawn_avoid_loop(cx);
    Ok(())
}

fn spawn_hotkey_loop(mut rx: HotkeyReceiver, event_bus: EventBus, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(event) = rx.recv().await {
            let quitting = cx.update(|app_cx| app_cx.global::<AppRuntime>().is_quitting());
            if quitting {
                break;
            }
            match event {
                HotkeyEvent::ToggleLauncher => {
                    if let Err(err) = event_bus.send_command(AppCommand::ToggleLauncher) {
                        tracing::warn!(?err, "failed to dispatch hotkey ToggleLauncher");
                    }
                }
                HotkeyEvent::ToggleSidebar => {
                    if let Err(err) = event_bus.send_command(AppCommand::ToggleSidebar) {
                        tracing::warn!(?err, "failed to dispatch hotkey ToggleSidebar");
                    }
                }
                HotkeyEvent::TogglePinWindow => {
                    let enabled = cx.update(|app_cx| {
                        app_cx
                            .global::<AppRuntime>()
                            .state()
                            .config()
                            .features()
                            .pin_window()
                    });
                    if !enabled {
                        continue;
                    }
                    if let Err(err) = event_bus.send_command(AppCommand::TogglePinActiveWindow) {
                        tracing::warn!(?err, "failed to dispatch hotkey TogglePinActiveWindow");
                    }
                }
                HotkeyEvent::ToggleSidebarTab(tab) => {
                    let enabled = cx.update(|app_cx| {
                        tab.is_enabled(app_cx.global::<AppRuntime>().state().config().features())
                    });
                    if !enabled {
                        continue;
                    }
                    if let Err(err) = event_bus.send_command(AppCommand::ToggleSidebarTab(tab)) {
                        tracing::warn!(?err, ?tab, "failed to dispatch hotkey ToggleSidebarTab");
                    }
                }
            }
        }
    })
    .detach();
}

pub(super) fn spawn_media_loop(controller: SmtcController, cx: &mut App) {
    let initial = controller.state();
    cx.update_global::<AppRuntime, _>(|runtime, _| {
        runtime.update_live_media(initial);
    });

    let mut rx = controller.subscribe();
    cx.spawn(async move |cx: &mut AsyncApp| {
        while rx.changed().await.is_ok() {
            let session = rx.borrow_and_update().clone();
            let quitting = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    if runtime.is_quitting() {
                        return true;
                    }
                    runtime.update_live_media(session);
                    false
                })
            });
            if quitting {
                break;
            }
        }
    })
    .detach();
}

fn spawn_initial_windows(cx: &mut App) {
    let notch_task = notch_window::open_notch_window(cx);
    cx.spawn(async move |cx: &mut AsyncApp| match notch_task.await {
        Ok(handle) => {
            let (hwnd, should_show) = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    runtime.set_notch_window(handle);
                    (
                        runtime.notch_platform_handle(),
                        runtime.state().notch_state() != NotchState::Hidden,
                    )
                })
            });
            if let Some(hwnd) = hwnd {
                let (monitor, rect) =
                    notch_window::apply_notch_platform_and_redock(hwnd, should_show);
                cx.update(|app_cx| {
                    app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                        if let Some(monitor) = monitor {
                            runtime.set_notch_monitor(monitor);
                        }
                        if let Some(rect) = rect {
                            runtime.set_notch_window_rect(rect);
                        }
                    });
                    let _ = handle.update(app_cx, |_, window, cx| window.bounds_changed(cx));
                });
            }
        }
        Err(err) => tracing::error!(?err, "failed to open notch_win"),
    })
    .detach();
    // `sidebar_win`, `launcher_win`, and `tray_menu_win` are lazily created on first user open
    // and torn down after 15-20s hidden idle to keep steady-state RAM/VRAM minimal.
}
