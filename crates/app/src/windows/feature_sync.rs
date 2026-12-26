use std::time::Duration;

use core_state::{AppCommand, ShortcutsConfig, StateEvent};
use gpui_kit::{AsyncApp, BorrowAppContext as _};
use lyrics::LyricCache;

const CONFIG_SAVE_DEBOUNCE: Duration = Duration::from_millis(150);

use crate::state::{AppRuntime, ConfigSideEffects};
use crate::windows::{
    agent_loop, launcher_window, lazy_services, notch_window, pin_actions, sidebar_window,
    sticker_window,
};

/// Executes platform, window, and persistence side effects emitted by `AppRuntime::apply_command`.
///
/// Must always be called **outside** any GPUI `App` mutable borrow.
pub(crate) async fn apply_config_effects(effects: ConfigSideEffects, cx: &mut AsyncApp) {
    if let Some(cfg) = effects.save_config {
        let save_gen = cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| runtime.begin_config_save(cfg))
        });
        let save_task = cx.spawn(async move |cx: &mut AsyncApp| {
            cx.background_executor().timer(CONFIG_SAVE_DEBOUNCE).await;
            let snapshot = cx.update(|app_cx| {
                app_cx
                    .global::<AppRuntime>()
                    .pending_config_save_if_gen(save_gen)
            });
            if let Some(latest_cfg) = snapshot {
                let saved_ok = cx
                    .background_executor()
                    .spawn(async move {
                        if let Err(err) = latest_cfg.save_default() {
                            tracing::warn!(?err, "[config] failed to save config.toml");
                            return false;
                        }
                        true
                    })
                    .await;
                if saved_ok {
                    cx.update(|app_cx| {
                        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                            runtime.finish_config_save(save_gen);
                        });
                    });
                }
            }
        });
        cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.set_config_save_task(save_gen, save_task);
            });
        });
    }

    if let Some(enabled) = effects.sync_telemetry {
        cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.sync_telemetry_enabled(enabled);
            });
        });
    }

    if let Some(enabled) = effects.sync_agent_server {
        let next_expiry = cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| runtime.sync_agent_server(enabled))
        });
        agent_loop::reschedule_expiry(next_expiry, cx);
    }

    if let Some(bindings) = effects.sync_hotkeys {
        cx.update(|app_cx| {
            app_cx.global::<AppRuntime>().sync_hotkeys(bindings);
        });
    }

    if let Some(shortcuts) = effects.apply_shortcuts {
        spawn_apply_shortcuts_silent(shortcuts, cx);
    }

    if let Some((max_items, max_image_mb)) = effects.clipboard_limits {
        let (service, bus) = cx.update(|app_cx| {
            let runtime = app_cx.global::<AppRuntime>();
            (runtime.clipboard_service(), runtime.event_bus())
        });
        if let Some(service) = service {
            let max_bytes = max_image_mb.saturating_mul(1024 * 1024);
            cx.spawn(async move |cx: &mut AsyncApp| {
                let result = cx
                    .background_executor()
                    .spawn(async move { service.set_limits(max_items, max_bytes) })
                    .await;
                match result {
                    Ok(pruned) if pruned > 0 => {
                        tracing::info!(
                            pruned,
                            max_items,
                            max_image_mb,
                            "[clipboard] pruned entries after limit update"
                        );
                        let _ = bus.send_command(AppCommand::NotifyClipboardChanged);
                    }
                    Ok(_) => {}
                    Err(err) => {
                        tracing::warn!(
                            ?err,
                            max_items,
                            max_image_mb,
                            "[clipboard] failed to apply updated retention limits"
                        );
                    }
                }
            })
            .detach();
        }
    }

    if effects.hide_launcher {
        launcher_window::hide_launcher(cx);
    }

    if effects.hide_sidebar {
        sidebar_window::hide_sidebar(cx);
    }

    if effects.close_all_stickers {
        sticker_window::close_all_sticker_windows(cx);
    }

    if effects.ensure_media_service {
        lazy_services::ensure_media_services(cx);
    }

    if effects.ensure_blackhole_service {
        lazy_services::ensure_blackhole_service(cx);
    }

    if effects.ensure_clipboard_service {
        lazy_services::ensure_clipboard_service(cx);
    }

    if effects.ensure_launcher_service {
        lazy_services::ensure_launcher_service(cx);
    }

    if effects.ensure_pin_service {
        cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.ensure_pin_window_service();
            });
        });
    }

    if effects.unpin_all_silent {
        let handle = cx.update(|app_cx| app_cx.global::<AppRuntime>().pin_window_handle());
        if let Some(handle) = handle {
            pin_actions::spawn_unpin_all_silent(handle, cx);
        }
    }

    if effects.rescale_notch {
        let hwnd = cx.update(|app_cx| app_cx.global::<AppRuntime>().notch_platform_handle());
        if let Some(hwnd) = hwnd {
            let (monitor, rect) = notch_window::redock_notch_window(hwnd);
            cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    if let Some(monitor) = monitor {
                        runtime.set_notch_monitor(monitor);
                    }
                    if let Some(rect) = rect {
                        runtime.set_notch_window_rect(rect);
                    }
                });
            });
        }
    }

    if let Some(dark_mode) = effects.sync_dark_mode {
        let (settings_hwnd, sidebar_hwnd, detail_hwnd) = cx.update(|app_cx| {
            crate::windows::apply_app_theme(dark_mode, app_cx);
            let runtime = app_cx.global::<AppRuntime>();
            (
                runtime.settings_platform_handle(),
                runtime.sidebar_platform_handle(),
                runtime.clipboard_detail_platform_handle(),
            )
        });
        if let Some(hwnd) = settings_hwnd
            && let Err(err) = win_platform::apply_settings_window_theme(hwnd, dark_mode)
        {
            tracing::warn!(?err, "failed to update settings_win DWM dark mode");
        }
        if let Some(hwnd) = sidebar_hwnd
            && let Err(err) = win_platform::apply_sidebar_window_theme(hwnd, dark_mode)
        {
            tracing::warn!(?err, "failed to update sidebar_win DWM dark mode");
        }
        if let Some(hwnd) = detail_hwnd
            && let Err(err) = win_platform::apply_settings_window_theme(hwnd, dark_mode)
        {
            tracing::warn!(?err, "failed to update clipboard_detail_win DWM dark mode");
        }
    }

    if let Some(enabled) = effects.set_autostart {
        let bus = cx.update(|app_cx| app_cx.global::<AppRuntime>().event_bus());
        cx.spawn(async move |cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { win_platform::set_autostart(enabled) })
                .await;
            if let Err(err) = result {
                tracing::warn!(?err, enabled, "[autostart] registry update failed");
                let _ = bus.send_command(AppCommand::SyncAutoStartResult {
                    enabled: !enabled,
                    error: Some(err.to_string()),
                });
            }
        })
        .detach();
    }
}

/// Applies updated global shortcuts on the hotkey thread and persists only on success.
pub(crate) fn spawn_apply_shortcuts(shortcuts: ShortcutsConfig, is_reset: bool, cx: &mut AsyncApp) {
    let (handle, bus) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (runtime.hotkey_handle(), runtime.event_bus())
    });
    let Some(handle) = handle else {
        bus.publish_event(StateEvent::SettingsToast {
            is_error: true,
            message: "全局热键服务不可用".to_owned(),
        });
        return;
    };
    let to_apply = shortcuts.clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let res = cx
            .background_executor()
            .spawn(async move { handle.apply_shortcuts(to_apply) })
            .await;
        match res {
            Ok(()) => {
                let _ = bus.send_command(AppCommand::CommitShortcuts(shortcuts));
                bus.publish_event(StateEvent::SettingsToast {
                    is_error: false,
                    message: if is_reset {
                        "已恢复默认快捷键".to_owned()
                    } else {
                        "快捷键已更新并生效".to_owned()
                    },
                });
            }
            Err(err) => {
                bus.publish_event(StateEvent::SettingsToast {
                    is_error: true,
                    message: err,
                });
            }
        }
    })
    .detach();
}

fn spawn_apply_shortcuts_silent(shortcuts: ShortcutsConfig, cx: &mut AsyncApp) {
    let handle = cx.update(|app_cx| app_cx.global::<AppRuntime>().hotkey_handle());
    let Some(handle) = handle else {
        return;
    };
    cx.spawn(async move |cx: &mut AsyncApp| {
        let res = cx
            .background_executor()
            .spawn(async move { handle.apply_shortcuts(shortcuts) })
            .await;
        if let Err(err) = res {
            tracing::warn!(%err, "[hotkey] failed to restore default shortcuts");
        }
    })
    .detach();
}

/// Opens the per-user WinNotch configuration & data directory in File Explorer.
pub(crate) fn handle_open_data_dir() {
    let dir = core_state::default_data_dir();
    if let Err(err) = win_platform::open_folder(&dir) {
        tracing::warn!(?err, ?dir, "[settings] failed to open data directory");
    }
}

/// Clears the SQLite lyrics cache through the running `LyricController` connection.
pub(crate) fn spawn_clear_lyrics_cache(cx: &mut AsyncApp) {
    let (lyric_ctrl, bus) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (runtime.lyric_controller(), runtime.event_bus())
    });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = match lyric_ctrl.clone() {
            Some(ctrl) => match ctrl.clear_cache().await {
                Ok(res) => res,
                Err(_) => {
                    cx.background_executor()
                        .spawn(
                            async move { LyricCache::open_default().and_then(|c| c.clear_all()) },
                        )
                        .await
                }
            },
            None => {
                cx.background_executor()
                    .spawn(async move { LyricCache::open_default().and_then(|c| c.clear_all()) })
                    .await
            }
        };
        match result {
            Ok(removed) => {
                if let Some(ctrl) = lyric_ctrl {
                    ctrl.clear();
                }
                bus.publish_event(StateEvent::LyricsCacheChanged);
                bus.publish_event(StateEvent::SettingsToast {
                    is_error: false,
                    message: format!("已清理 {removed} 条歌词缓存"),
                });
            }
            Err(err) => {
                tracing::warn!(?err, "[settings] failed to clear lyrics cache");
                bus.publish_event(StateEvent::SettingsToast {
                    is_error: true,
                    message: "清理歌词缓存失败".to_owned(),
                });
            }
        }
    })
    .detach();
}

/// Clears unpinned clipboard history entries on a background executor and notifies subscribers.
pub(crate) fn spawn_clear_clipboard_history(cx: &mut AsyncApp) {
    let (service, bus) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (runtime.clipboard_service(), runtime.event_bus())
    });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = cx
            .background_executor()
            .spawn(async move {
                match service {
                    Some(svc) => svc.clear_unpinned(),
                    None => clipboard::ClipboardService::open_default()
                        .and_then(|svc| svc.clear_unpinned()),
                }
            })
            .await;
        match result {
            Ok(removed) => {
                let _ = bus.send_command(AppCommand::NotifyClipboardChanged);
                bus.publish_event(StateEvent::SettingsToast {
                    is_error: false,
                    message: format!("已清理 {removed} 条未置顶剪贴板记录"),
                });
            }
            Err(err) => {
                tracing::warn!(?err, "[settings] failed to clear clipboard history");
                bus.publish_event(StateEvent::SettingsToast {
                    is_error: true,
                    message: "清理剪贴板缓存失败".to_owned(),
                });
            }
        }
    })
    .detach();
}

/// Clears all blackhole index rows without touching original files on disk.
pub(crate) fn spawn_clear_blackhole_history(cx: &mut AsyncApp) {
    let (service, bus) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (runtime.blackhole_service(), runtime.event_bus())
    });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result =
            cx.background_executor()
                .spawn(async move {
                    match service {
                        Some(svc) => svc.clear_all(),
                        None => blackhole::BlackholeService::open_default()
                            .and_then(|svc| svc.clear_all()),
                    }
                })
                .await;
        match result {
            Ok(removed) => {
                let _ = bus.send_command(AppCommand::SyncBlackholeCount(0));
                bus.publish_event(StateEvent::SettingsToast {
                    is_error: false,
                    message: format!("已清理 {removed} 项文件黑洞索引"),
                });
            }
            Err(err) => {
                tracing::warn!(?err, "[settings] failed to clear blackhole index");
                bus.publish_event(StateEvent::SettingsToast {
                    is_error: true,
                    message: "清理文件黑洞索引失败".to_owned(),
                });
            }
        }
    })
    .detach();
}

/// Clears all sticky notes stored in `plugins.db` and notifies subscribers.
pub(crate) fn spawn_clear_sticky_notes(cx: &mut AsyncApp) {
    let (service, bus) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (runtime.sticky_note_service(), runtime.event_bus())
    });
    let Some(service) = service else {
        bus.publish_event(StateEvent::SettingsToast {
            is_error: true,
            message: "贴一贴数据库不可用".to_owned(),
        });
        return;
    };
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = cx
            .background_executor()
            .spawn(async move { service.clear() })
            .await;
        match result {
            Ok(removed) => {
                bus.publish_event(StateEvent::StickyNotesChanged);
                bus.publish_event(StateEvent::SettingsToast {
                    is_error: false,
                    message: format!("已清理 {removed} 条贴一贴记录"),
                });
            }
            Err(err) => {
                tracing::warn!(?err, "[settings] failed to clear sticky notes");
                bus.publish_event(StateEvent::SettingsToast {
                    is_error: true,
                    message: "清理贴一贴记录失败".to_owned(),
                });
            }
        }
    })
    .detach();
}

/// Clears all sticker board index records and in-memory screenshots without touching disk files.
pub(crate) fn spawn_clear_sticker_board(cx: &mut AsyncApp) {
    let (service, bus) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (runtime.sticker_board_service(), runtime.event_bus())
    });
    let Some(service) = service else {
        bus.publish_event(StateEvent::SettingsToast {
            is_error: true,
            message: "贴图板数据库不可用".to_owned(),
        });
        return;
    };
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = cx
            .background_executor()
            .spawn(async move { service.clear() })
            .await;
        match result {
            Ok(removed) => {
                bus.publish_event(StateEvent::StickerBoardChanged);
                bus.publish_event(StateEvent::SettingsToast {
                    is_error: false,
                    message: format!("已清理 {removed} 张贴图板记录"),
                });
            }
            Err(err) => {
                tracing::warn!(?err, "[settings] failed to clear sticker board");
                bus.publish_event(StateEvent::SettingsToast {
                    is_error: true,
                    message: "清理贴图板记录失败".to_owned(),
                });
            }
        }
    })
    .detach();
}

/// Unpins the currently displayed sticky note on a background executor and broadcasts updates.
pub(crate) fn spawn_unpin_active_sticky_note(cx: &mut AsyncApp) {
    let (service, bus) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (runtime.sticky_note_service(), runtime.event_bus())
    });
    let Some(service) = service else {
        return;
    };
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = cx
            .background_executor()
            .spawn(async move { service.unpin_active() })
            .await;
        match result {
            Ok(true) => {
                bus.publish_event(StateEvent::StickyNotesChanged);
            }
            Ok(false) => {}
            Err(err) => {
                tracing::warn!(?err, "[sticky-note] failed to unpin active note");
            }
        }
    })
    .detach();
}
