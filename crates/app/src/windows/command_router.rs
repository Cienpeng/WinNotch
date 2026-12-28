use core_state::{AppCommand, CommandReceiver};
use gpui_kit::{App, AsyncApp, BorrowAppContext as _};

use crate::state::{AppRuntime, CommandOutcome};
use crate::windows::{
    agent_loop, clipboard_detail_window, feature_sync, launcher_window, pin_actions,
    settings_window, sidebar_window, sticker_window, tray_menu_window,
};

/// Spawns the foreground command router loop without head-of-line blocking on heavy/modal tasks.
pub(crate) fn spawn_command_loop(mut cmd_rx: CommandReceiver, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(command) = cmd_rx.recv().await {
            if matches!(command, AppCommand::Quit) {
                handle_quit(&mut cmd_rx, cx);
                break;
            }

            let outcome = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| runtime.apply_command(command))
            });

            match outcome {
                CommandOutcome::None => {}
                CommandOutcome::ConfigEffects(effects) => {
                    feature_sync::apply_config_effects(*effects, cx);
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
                CommandOutcome::ToggleSidebarTab(tab) => {
                    sidebar_window::toggle_sidebar_tab(tab, cx).await;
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
                    if win_platform::is_internal_drag_out_active() {
                        tracing::debug!("[blackhole] ignoring re-entrant drag-out request");
                        continue;
                    }
                    // Run modal OLE DoDragDrop in a detached UI task so `spawn_command_loop`
                    // remains responsive to incoming commands while Win32 pumps nested messages.
                    cx.spawn(async move |_: &mut AsyncApp| {
                        match win_platform::start_file_drag(&paths) {
                            Ok(outcome) => tracing::info!(
                                ?outcome,
                                count = paths.len(),
                                "[blackhole] drag-out finished"
                            ),
                            Err(err) => {
                                tracing::warn!(
                                    ?err,
                                    count = paths.len(),
                                    "[blackhole] drag-out failed"
                                )
                            }
                        }
                    })
                    .detach();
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
                CommandOutcome::InspectFileLocks(paths) => {
                    sidebar_window::open_file_lock_with_paths(paths, cx).await;
                }
                CommandOutcome::OpenStickerWindow(id) => {
                    // Decouple up-to-32 MiB sticker decode from the command loop.
                    cx.spawn(async move |cx: &mut AsyncApp| {
                        sticker_window::open_sticker_window(id, cx).await;
                    })
                    .detach();
                }
                CommandOutcome::ToggleStickerWindow(id) => {
                    cx.spawn(async move |cx: &mut AsyncApp| {
                        sticker_window::toggle_sticker_window(id, cx).await;
                    })
                    .detach();
                }
                CommandOutcome::CloseStickerWindow(id) => {
                    sticker_window::close_sticker_window(&id, cx);
                }
                CommandOutcome::CloseAllStickerWindows => {
                    sticker_window::close_all_sticker_windows(cx);
                }
                CommandOutcome::Quit => {
                    handle_quit(&mut cmd_rx, cx);
                    break;
                }
            }
        }
    })
    .detach();
}

/// Commits uncommitted settings inputs, flushes `config.toml`, closes auxiliary windows, and quits.
fn handle_quit(cmd_rx: &mut CommandReceiver, cx: &mut AsyncApp) {
    // 1. Commit any focused/unblurred numeric inputs in SettingsWindow before tearing down.
    settings_window::commit_pending_settings_inputs(cx);

    // 2. Drain any config commands just emitted by `commit_pending_inputs` into `AppRuntime`
    //    so `finalize_quit()` flushes the latest edits synchronously to `config.toml`.
    while let Ok(pending) = cmd_rx.try_recv() {
        if matches!(pending, AppCommand::Quit) {
            continue;
        }
        cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                if let CommandOutcome::ConfigEffects(effects) = runtime.apply_command(pending)
                    && let Some(cfg) = effects.save_config
                {
                    let _ = runtime.begin_config_save(cfg);
                }
            });
        });
    }

    // 3. Flush pending config save and shut down background services.
    cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| runtime.finalize_quit());
    });

    // 4. Destroy all secondary & auxiliary windows cleanly before quitting GPUI.
    tray_menu_window::destroy_tray_menu_now(cx);
    launcher_window::destroy_launcher_now(cx);
    sidebar_window::destroy_sidebar_now(cx);
    settings_window::close_settings(cx);
    clipboard_detail_window::close_clipboard_detail(cx);
    sticker_window::close_all_sticker_windows(cx);

    cx.update(|app_cx| app_cx.quit());
}
