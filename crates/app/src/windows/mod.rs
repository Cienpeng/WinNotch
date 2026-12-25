mod agent_loop;
mod avoid_loop;
mod blackhole_loop;
mod clipboard_detail_window;
mod clipboard_loop;
mod feature_sync;
mod launcher_window;
mod lazy_services;
pub(crate) mod notch_window;
mod pin_actions;
mod settings_window;
mod sidebar_window;
mod sticker_window;
mod tray_menu_window;

use anyhow::Result;
use core_state::{AppCommand, AppConfig, AppState, CommandReceiver, EventBus};
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, AsyncApp, BorrowAppContext as _};
use media_smtc::{MediaController as _, SessionFilterConfig, SmtcController};
use win_platform::{HotkeyEvent, HotkeyReceiver};

use crate::state::{AgentRuntime, AppRuntime, CommandOutcome, hotkey_bindings_for};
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

/// Initializes `AppRuntime`, system tray, SMTC monitor, dual windows (`notch_win` + hidden `sidebar_win`),
/// the foreground command loop, and the conflict-avoidance loop.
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
    let media_controller = if initial_features.media_lyrics() {
        let filter = SessionFilterConfig::new()
            .with_ignore_browser_sessions(initial_state.config().ignore_browser_sessions());
        match media_smtc::start_smtc_monitor(filter) {
            Ok(controller) => Some(controller),
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "failed to start SMTC monitor; continuing without live media"
                );
                None
            }
        }
    } else {
        None
    };
    let lyric_controller = if initial_features.media_lyrics() {
        match lyrics::start_lyric_service() {
            Ok(controller) => Some(controller),
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "failed to start lyric service; continuing without live lyrics"
                );
                None
            }
        }
    } else {
        None
    };
    let blackhole_service = if initial_features.blackhole() {
        match blackhole::BlackholeService::open_default() {
            Ok(service) => {
                match service.count() {
                    Ok(count) => {
                        initial_state.set_blackhole_count(count);
                    }
                    Err(err) => {
                        tracing::warn!(?err, "failed to read initial blackhole count");
                    }
                }
                Some(service)
            }
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "failed to open blackhole store; continuing without persistence"
                );
                None
            }
        }
    } else {
        None
    };
    let clipboard_service = if initial_features.clipboard() {
        let max_items = initial_features.clipboard_max_items();
        let max_image_bytes = initial_features
            .clipboard_image_cache_mb()
            .saturating_mul(1024 * 1024);
        match clipboard::ClipboardService::open_default_with_limits(max_items, max_image_bytes) {
            Ok(service) => Some(service),
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "failed to open clipboard history store; continuing without clipboard archive"
                );
                None
            }
        }
    } else {
        None
    };
    let (clipboard_watcher_guard, clipboard_rx) = if initial_features.clipboard() {
        match win_platform::start_clipboard_watcher() {
            Ok((guard, rx)) => (Some(guard), Some(rx)),
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "failed to start clipboard watcher; continuing without live capture"
                );
                (None, None)
            }
        }
    } else {
        (None, None)
    };
    let (sticky_note_service, sticker_board_service) = match plugins_db::PluginsDb::open_default() {
        Ok(db) => {
            let sticky = match sticky_note::StickyNoteService::open_shared(db.clone()) {
                Ok(service) => Some(service),
                Err(err) => {
                    tracing::warn!(
                        ?err,
                        "failed to init sticky_notes table in plugins.db; continuing without sticky notes"
                    );
                    None
                }
            };
            let sticker = match sticker_board::StickerBoardService::open_shared(db) {
                Ok(service) => Some(service),
                Err(err) => {
                    tracing::warn!(
                        ?err,
                        "failed to init sticker_board_items table in plugins.db; continuing without sticker board"
                    );
                    None
                }
            };
            (sticky, sticker)
        }
        Err(err) => {
            tracing::warn!(
                ?err,
                "failed to open plugins.db; continuing without sticky notes or sticker board"
            );
            (None, None)
        }
    };
    let launcher_service = launcher::LauncherService::new();
    let everything_client = if initial_features.launcher() {
        match win_platform::EverythingClient::start() {
            Ok(client) => Some(client),
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "failed to start Everything IPC worker; file search disabled"
                );
                None
            }
        }
    } else {
        None
    };
    let (pin_window_guard, pin_window_handle) = if initial_features.pin_window() {
        match win_platform::start_pin_window_service(pin_window::BorderStyle::default()) {
            Ok((guard, handle)) => (Some(guard), Some(handle)),
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "failed to start pin-window tracker; continuing without Always-on-Top"
                );
                (None, None)
            }
        }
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

    cx.set_global(AppRuntime::new(
        initial_state,
        event_bus.clone(),
        tray,
        media_controller.clone(),
        lyric_controller,
        blackhole_service,
        clipboard_service,
        sticky_note_service,
        sticker_board_service,
        launcher_service.clone(),
        everything_client,
        clipboard_watcher_guard,
        telemetry_service,
        agent_runtime,
        hotkey_guard,
        pin_window_guard,
        pin_window_handle,
    ));

    if initial_features.launcher() {
        cx.background_executor()
            .spawn(async move {
                match launcher_service.refresh_app_index() {
                    Ok(count) => tracing::info!(count, "[launcher] indexed Start Menu apps"),
                    Err(err) => tracing::warn!(?err, "[launcher] failed to index Start Menu apps"),
                }
            })
            .detach();
    }

    spawn_initial_windows(event_bus.clone(), initial_features.blackhole(), cx);
    spawn_command_loop(cmd_rx, cx);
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

fn spawn_initial_windows(event_bus: EventBus, register_blackhole_drop: bool, cx: &mut App) {
    let notch_task = notch_window::open_notch_window(cx);
    cx.spawn(async move |cx: &mut AsyncApp| match notch_task.await {
        Ok(handle) => {
            let hwnd = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    runtime.set_notch_window(handle);
                    runtime.notch_platform_handle()
                })
            });
            if let Some(hwnd) = hwnd {
                let (monitor, rect) = notch_window::redock_notch_window(hwnd);
                let drop_registration =
                    register_blackhole_drop.then(|| win_platform::register_drop_target(hwnd));
                cx.update(|app_cx| {
                    app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                        if let Some(monitor) = monitor {
                            runtime.set_notch_monitor(monitor);
                        }
                        if let Some(rect) = rect {
                            runtime.set_notch_window_rect(rect);
                        }
                    });
                    if let Some(drop_res) = drop_registration {
                        match drop_res {
                            Ok((guard, drop_rx)) => {
                                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                                    runtime.set_drop_target_guard(guard);
                                });
                                blackhole_loop::spawn_blackhole_loop(drop_rx, event_bus, app_cx);
                            }
                            Err(err) => {
                                tracing::warn!(
                                    ?err,
                                    "failed to register OLE drop target on notch_win"
                                );
                            }
                        }
                    }
                    let _ = handle.update(app_cx, |_, window, cx| window.bounds_changed(cx));
                });
            }
        }
        Err(err) => tracing::error!(?err, "failed to open notch_win"),
    })
    .detach();
    // `sidebar_win` and `launcher_win` are lazily created on first user open to cut startup RAM/VRAM.
}

fn spawn_command_loop(mut cmd_rx: CommandReceiver, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(command) = cmd_rx.recv().await {
            let outcome = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| runtime.apply_command(command))
            });

            match outcome {
                CommandOutcome::None => {}
                CommandOutcome::ConfigEffects(effects) => {
                    feature_sync::apply_config_effects(*effects, cx).await;
                }
                CommandOutcome::LauncherVisibility(true) => {
                    launcher_window::show_launcher(cx).await;
                }
                CommandOutcome::LauncherVisibility(false) => {
                    launcher_window::hide_launcher(cx);
                }
                CommandOutcome::ResizeLauncher(expanded) => {
                    launcher_window::resize_launcher(cx, expanded);
                }
                CommandOutcome::TogglePinActiveWindow => {
                    let (handle, bus) = cx.update(|app_cx| {
                        let runtime = app_cx.global::<AppRuntime>();
                        (runtime.pin_window_handle(), runtime.event_bus())
                    });
                    if let Some(handle) = handle {
                        pin_actions::spawn_toggle_pin_active(handle, bus, cx);
                    }
                }
                CommandOutcome::UnpinAllWindows => {
                    let (handle, bus) = cx.update(|app_cx| {
                        let runtime = app_cx.global::<AppRuntime>();
                        (runtime.pin_window_handle(), runtime.event_bus())
                    });
                    if let Some(handle) = handle {
                        pin_actions::spawn_unpin_all(handle, bus, cx);
                    }
                }
                CommandOutcome::SidebarVisibility(true) => {
                    sidebar_window::show_sidebar(cx).await;
                }
                CommandOutcome::SidebarVisibility(false) => {
                    sidebar_window::hide_sidebar(cx);
                }
                CommandOutcome::SuspendHotkeys => {
                    cx.update(|app_cx| app_cx.global::<AppRuntime>().suspend_hotkeys());
                }
                CommandOutcome::ResumeHotkeys => {
                    cx.update(|app_cx| app_cx.global::<AppRuntime>().resume_hotkeys());
                }
                CommandOutcome::ApplyShortcuts {
                    shortcuts,
                    is_reset,
                } => {
                    feature_sync::spawn_apply_shortcuts(shortcuts, is_reset, cx);
                }
                CommandOutcome::StartFileDrag(paths) => {
                    sidebar_window::hide_sidebar(cx);
                    match win_platform::start_file_drag(&paths) {
                        Ok(outcome) => tracing::info!(
                            ?outcome,
                            count = paths.len(),
                            "[blackhole] drag-out finished"
                        ),
                        Err(err) => {
                            tracing::warn!(?err, count = paths.len(), "[blackhole] drag-out failed")
                        }
                    }
                }
                CommandOutcome::OpenSettings => {
                    settings_window::open_or_focus_settings(cx).await;
                }
                CommandOutcome::OpenClipboardDetail(text) => {
                    clipboard_detail_window::open_or_update_clipboard_detail(text, cx).await;
                }
                CommandOutcome::CloseClipboardDetail => {
                    clipboard_detail_window::close_clipboard_detail(cx);
                }
                CommandOutcome::ShowTrayMenu {
                    x,
                    y,
                    from_left_click,
                } => {
                    tray_menu_window::show_tray_menu(x, y, from_left_click, cx).await;
                }
                CommandOutcome::HideTrayMenu => {
                    tray_menu_window::hide_tray_menu(cx);
                }
                CommandOutcome::DismissActiveAgent => {
                    let next_expiry = cx.update(|app_cx| {
                        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                            runtime.dismiss_active_agent()
                        })
                    });
                    agent_loop::reschedule_expiry(next_expiry, cx);
                }
                CommandOutcome::CloseSettings => {
                    settings_window::close_settings(cx);
                }
                CommandOutcome::OpenDataDir => {
                    feature_sync::handle_open_data_dir();
                }
                CommandOutcome::ClearLyricsCache => {
                    feature_sync::spawn_clear_lyrics_cache(cx);
                }
                CommandOutcome::ClearBlackholeHistory => {
                    feature_sync::spawn_clear_blackhole_history(cx);
                }
                CommandOutcome::ClearClipboardHistory => {
                    feature_sync::spawn_clear_clipboard_history(cx);
                }
                CommandOutcome::ClearStickyNotes => {
                    feature_sync::spawn_clear_sticky_notes(cx);
                }
                CommandOutcome::ClearStickerBoard => {
                    sticker_window::close_all_sticker_windows(cx);
                    feature_sync::spawn_clear_sticker_board(cx);
                }
                CommandOutcome::UnpinActiveStickyNote => {
                    feature_sync::spawn_unpin_active_sticky_note(cx);
                }
                CommandOutcome::ToggleStickerWindow(id) => {
                    sticker_window::toggle_sticker_window(id, cx).await;
                }
                CommandOutcome::CloseStickerWindow(id) => {
                    sticker_window::close_sticker_window(&id, cx);
                }
                CommandOutcome::CloseAllStickerWindows => {
                    sticker_window::close_all_sticker_windows(cx);
                }
                CommandOutcome::Quit => {
                    tray_menu_window::hide_tray_menu(cx);
                    clipboard_detail_window::close_clipboard_detail(cx);
                    sticker_window::close_all_sticker_windows(cx);
                    cx.update(|app_cx| app_cx.quit());
                    break;
                }
            }
        }
    })
    .detach();
}
