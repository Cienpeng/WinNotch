use core_state::StateEvent;
use gpui_kit::{AsyncApp, BorrowAppContext as _};
use media_smtc::SessionFilterConfig;

use crate::state::AppRuntime;
use crate::windows::{blackhole_loop, clipboard_loop};

/// Lazily initializes SMTC media and lyric workers if the app started with `media_lyrics = false`.
pub(crate) fn ensure_media_services(cx: &mut AsyncApp) {
    let (need_media, need_lyrics, ignore_browser, quitting) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (
            runtime.media_controller().is_none(),
            runtime.lyric_controller().is_none(),
            runtime.state().config().ignore_browser_sessions(),
            runtime.is_quitting(),
        )
    });
    if quitting || (!need_media && !need_lyrics) {
        return;
    }

    let new_media = need_media.then(|| {
        let filter = SessionFilterConfig::new().with_ignore_browser_sessions(ignore_browser);
        match media_smtc::start_smtc_monitor(filter) {
            Ok(ctrl) => Some(ctrl),
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "[lazy-init] failed to start SMTC monitor on runtime toggle-on"
                );
                None
            }
        }
    });
    let new_lyrics = need_lyrics.then(|| match lyrics::start_lyric_service() {
        Ok(ctrl) => Some(ctrl),
        Err(err) => {
            tracing::warn!(
                ?err,
                "[lazy-init] failed to start lyric service on runtime toggle-on"
            );
            None
        }
    });

    let started_media = new_media.flatten();
    let started_lyrics = new_lyrics.flatten();
    if started_media.is_none() && started_lyrics.is_none() {
        return;
    }

    cx.update(|app_cx| {
        let media_for_loop = started_media.clone();
        let bus = app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            if let Some(ctrl) = started_media {
                runtime.set_media_controller(ctrl);
            }
            if let Some(ctrl) = started_lyrics {
                runtime.set_lyric_controller(ctrl);
            }
            runtime.event_bus()
        });
        if let Some(ctrl) = media_for_loop {
            super::spawn_media_loop(ctrl, app_cx);
        } else {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.reapply_live_media();
            });
        }
        bus.publish_event(StateEvent::ServicesChanged);
    });
}

/// Lazily opens `BlackholeService` and registers the OLE drop target if started with `blackhole = false`.
pub(crate) fn ensure_blackhole_service(cx: &mut AsyncApp) {
    let (need_service, need_drop, hwnd, quitting, bus) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (
            runtime.blackhole_service().is_none(),
            !runtime.has_drop_target(),
            runtime.notch_platform_handle(),
            runtime.is_quitting(),
            runtime.event_bus(),
        )
    });
    if quitting || (!need_service && (!need_drop || hwnd.is_none())) {
        return;
    }

    let mut changed = false;
    if need_service {
        match blackhole::BlackholeService::open_default() {
            Ok(service) => {
                let count = service.count().unwrap_or(0);
                cx.update(|app_cx| {
                    app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                        runtime.set_blackhole_service(service, count);
                    });
                });
                changed = true;
            }
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "[lazy-init] failed to open blackhole store on runtime toggle-on"
                );
            }
        }
    }

    if need_drop && let Some(hwnd) = hwnd {
        match win_platform::register_drop_target(hwnd) {
            Ok((guard, drop_rx)) => {
                cx.update(|app_cx| {
                    app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                        runtime.set_drop_target_guard(guard);
                    });
                    blackhole_loop::spawn_blackhole_loop(drop_rx, bus.clone(), app_cx);
                });
                changed = true;
            }
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "[lazy-init] failed to register OLE drop target on runtime toggle-on"
                );
            }
        }
    }

    if changed {
        bus.publish_event(StateEvent::ServicesChanged);
    }
}

/// Lazily opens `ClipboardService` and starts the Win32 clipboard watcher if started with `clipboard = false`.
pub(crate) fn ensure_clipboard_service(cx: &mut AsyncApp) {
    let (need_service, need_watcher, max_items, max_image_mb, quitting, bus) =
        cx.update(|app_cx| {
            let runtime = app_cx.global::<AppRuntime>();
            let features = runtime.state().config().features();
            (
                runtime.clipboard_service().is_none(),
                !runtime.has_clipboard_watcher(),
                features.clipboard_max_items(),
                features.clipboard_image_cache_mb(),
                runtime.is_quitting(),
                runtime.event_bus(),
            )
        });
    if quitting || (!need_service && !need_watcher) {
        return;
    }

    let mut changed = false;
    if need_service {
        let max_image_bytes = max_image_mb.saturating_mul(1024 * 1024);
        match clipboard::ClipboardService::open_default_with_limits(max_items, max_image_bytes) {
            Ok(service) => {
                cx.update(|app_cx| {
                    app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                        runtime.set_clipboard_service(service);
                    });
                });
                changed = true;
            }
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "[lazy-init] failed to open clipboard store on runtime toggle-on"
                );
            }
        }
    }

    if need_watcher {
        match win_platform::start_clipboard_watcher() {
            Ok((guard, rx)) => {
                cx.update(|app_cx| {
                    app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                        runtime.set_clipboard_watcher_guard(guard);
                    });
                    clipboard_loop::spawn_clipboard_loop(rx, bus.clone(), app_cx);
                });
                changed = true;
            }
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "[lazy-init] failed to start clipboard watcher on runtime toggle-on"
                );
            }
        }
    }

    if changed {
        bus.publish_event(StateEvent::ServicesChanged);
    }
}

/// Lazily starts `EverythingClient` and indexes Start Menu apps if started with `launcher = false`.
pub(crate) fn ensure_launcher_service(cx: &mut AsyncApp) {
    let (need_everything, need_index, launcher_service, quitting, bus) = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            let need_index = runtime.mark_launcher_apps_indexing();
            (
                runtime.everything_client().is_none(),
                need_index,
                runtime.launcher_service(),
                runtime.is_quitting(),
                runtime.event_bus(),
            )
        })
    });
    if quitting || (!need_everything && !need_index) {
        return;
    }

    if need_everything {
        match win_platform::EverythingClient::start() {
            Ok(client) => {
                cx.update(|app_cx| {
                    app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                        runtime.set_everything_client(client);
                    });
                });
                bus.publish_event(StateEvent::ServicesChanged);
            }
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "[lazy-init] failed to start Everything IPC worker on runtime toggle-on"
                );
            }
        }
    }

    if need_index {
        cx.background_executor()
            .spawn(async move {
                match launcher_service.refresh_app_index() {
                    Ok(count) => {
                        tracing::info!(count, "[lazy-init] indexed Start Menu apps");
                    }
                    Err(err) => {
                        tracing::warn!(?err, "[lazy-init] failed to index Start Menu apps");
                    }
                }
            })
            .detach();
    }
}
