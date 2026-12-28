use blackhole::BlackholeService;
use clipboard::ClipboardService;
use core_state::StateEvent;
use gpui_kit::{AsyncApp, BorrowAppContext as _};
use launcher::LauncherService;
use lyrics::LyricController;
use media_smtc::{SessionFilterConfig, SmtcController};
use plugins_db::PluginsDb;
use sticker_board::StickerBoardService;
use sticky_note::StickyNoteService;
use win_platform::{
    ClipboardWatcherGuard, ClipboardWatcherReceiver, EverythingClient, PinWindowGuard,
    PinWindowHandle,
};

use crate::state::AppRuntime;
use crate::windows::{agent_loop, clipboard_loop};

// ---------------------------------------------------------------------------
// Shared synchronous service constructors (used by both bootstrap & lazy init)
// ---------------------------------------------------------------------------

pub(crate) fn start_media_controller(ignore_browser: bool) -> Option<SmtcController> {
    let filter = SessionFilterConfig::new().with_ignore_browser_sessions(ignore_browser);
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
}

pub(crate) fn start_lyric_controller() -> Option<LyricController> {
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
}

pub(crate) fn open_blackhole_service() -> Option<BlackholeService> {
    match blackhole::BlackholeService::open_default() {
        Ok(service) => Some(service),
        Err(err) => {
            tracing::warn!(
                ?err,
                "failed to open blackhole store; continuing without persistence"
            );
            None
        }
    }
}

pub(crate) fn open_clipboard_service(
    max_items: usize,
    max_image_mb: u64,
) -> Option<ClipboardService> {
    let max_image_bytes = max_image_mb.saturating_mul(1024 * 1024);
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
}

pub(crate) fn start_clipboard_watcher() -> (
    Option<ClipboardWatcherGuard>,
    Option<ClipboardWatcherReceiver>,
) {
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
}

pub(crate) fn open_plugins_services(
    need_sticky: bool,
    need_sticker: bool,
) -> (
    Option<PluginsDb>,
    Option<StickyNoteService>,
    Option<StickerBoardService>,
) {
    if !need_sticky && !need_sticker {
        return (None, None, None);
    }
    let db = match PluginsDb::open_default() {
        Ok(db) => db,
        Err(err) => {
            tracing::warn!(
                ?err,
                "failed to open plugins.db; continuing without sticky notes or sticker board"
            );
            return (None, None, None);
        }
    };
    let sticky = if need_sticky {
        match StickyNoteService::open_shared(db.clone()) {
            Ok(service) => Some(service),
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "failed to init sticky_notes table in plugins.db; continuing without sticky notes"
                );
                None
            }
        }
    } else {
        None
    };
    let sticker = if need_sticker {
        match StickerBoardService::open_shared(db.clone()) {
            Ok(service) => Some(service),
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "failed to init sticker_board_items table in plugins.db; continuing without sticker board"
                );
                None
            }
        }
    } else {
        None
    };
    let keep_db = (sticky.is_some() || sticker.is_some()).then_some(db);
    (keep_db, sticky, sticker)
}

pub(crate) fn start_everything_client() -> Option<EverythingClient> {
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
}

pub(crate) fn start_pin_window_service() -> (Option<PinWindowGuard>, Option<PinWindowHandle>) {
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
}

// ---------------------------------------------------------------------------
// Non-blocking runtime lazy initialization (offloads blocking startup work)
// ---------------------------------------------------------------------------

/// Lazily initializes SMTC media and lyric workers on a background executor without blocking commands.
pub(crate) fn spawn_ensure_media_services(cx: &mut AsyncApp) {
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

    cx.spawn(async move |cx: &mut AsyncApp| {
        let (started_media, started_lyrics) = cx
            .background_executor()
            .spawn(async move {
                let media = need_media
                    .then(|| start_media_controller(ignore_browser))
                    .flatten();
                let lyrics = need_lyrics.then(start_lyric_controller).flatten();
                (media, lyrics)
            })
            .await;

        if started_media.is_none() && started_lyrics.is_none() {
            return;
        }

        let (discard_media, discard_lyrics) = cx.update(|app_cx| {
            let enabled = {
                let runtime = app_cx.global::<AppRuntime>();
                !runtime.is_quitting() && runtime.state().config().features().media_lyrics()
            };
            if !enabled {
                return (started_media, started_lyrics);
            }

            let mut installed_media: Option<SmtcController> = None;
            let mut drop_media: Option<SmtcController> = None;
            let mut drop_lyrics: Option<LyricController> = None;
            let mut changed = false;

            let bus = app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                if let Some(ctrl) = started_media {
                    if runtime.media_controller().is_none() {
                        installed_media = Some(ctrl.clone());
                        runtime.set_media_controller(ctrl);
                        changed = true;
                    } else {
                        drop_media = Some(ctrl);
                    }
                }
                if let Some(ctrl) = started_lyrics {
                    if runtime.lyric_controller().is_none() {
                        runtime.set_lyric_controller(ctrl);
                        changed = true;
                    } else {
                        drop_lyrics = Some(ctrl);
                    }
                }
                runtime.event_bus()
            });

            if let Some(ctrl) = installed_media {
                super::spawn_media_loop(ctrl, app_cx);
            } else if changed {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    runtime.reapply_live_media();
                });
            }
            if changed {
                bus.publish_event(StateEvent::ServicesChanged);
            }
            (drop_media, drop_lyrics)
        });

        drop_off_thread((discard_media, discard_lyrics), cx);
    })
    .detach();
}

/// Lazily opens `BlackholeService` on a background executor without blocking commands.
pub(crate) fn spawn_ensure_blackhole_service(cx: &mut AsyncApp) {
    let (need_service, quitting) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (runtime.blackhole_service().is_none(), runtime.is_quitting())
    });
    if quitting || !need_service {
        return;
    }

    cx.spawn(async move |cx: &mut AsyncApp| {
        let opened = cx
            .background_executor()
            .spawn(async move {
                let service = open_blackhole_service()?;
                let count = service.count().unwrap_or(0);
                Some((service, count))
            })
            .await;

        let Some((service, count)) = opened else {
            return;
        };

        let discard = cx.update(|app_cx| {
            let (keep, bus) = {
                let runtime = app_cx.global::<AppRuntime>();
                let keep = !runtime.is_quitting()
                    && runtime.state().config().features().blackhole()
                    && runtime.blackhole_service().is_none();
                (keep, runtime.event_bus())
            };
            if !keep {
                return Some(service);
            }
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.set_blackhole_service(service, count);
            });
            bus.publish_event(StateEvent::ServicesChanged);
            None
        });
        drop_off_thread(discard, cx);
    })
    .detach();
}

/// Lazily opens `ClipboardService` and starts the Win32 clipboard watcher off-thread.
pub(crate) fn spawn_ensure_clipboard_service(cx: &mut AsyncApp) {
    let (need_service, need_watcher, max_items, max_image_mb, quitting) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        let features = runtime.state().config().features();
        (
            runtime.clipboard_service().is_none(),
            !runtime.has_clipboard_watcher(),
            features.clipboard_max_items(),
            features.clipboard_image_cache_mb(),
            runtime.is_quitting(),
        )
    });
    if quitting || (!need_service && !need_watcher) {
        return;
    }

    cx.spawn(async move |cx: &mut AsyncApp| {
        let (started_svc, started_watcher) = cx
            .background_executor()
            .spawn(async move {
                let svc = need_service
                    .then(|| open_clipboard_service(max_items, max_image_mb))
                    .flatten();
                let watcher = if need_watcher {
                    match start_clipboard_watcher() {
                        (Some(guard), Some(rx)) => Some((guard, rx)),
                        _ => None,
                    }
                } else {
                    None
                };
                (svc, watcher)
            })
            .await;

        if started_svc.is_none() && started_watcher.is_none() {
            return;
        }

        let (discard_svc, discard_guard) = cx.update(|app_cx| {
            let enabled = {
                let runtime = app_cx.global::<AppRuntime>();
                !runtime.is_quitting() && runtime.state().config().features().clipboard()
            };
            if !enabled {
                return (started_svc, started_watcher.map(|(g, _)| g));
            }

            let mut drop_svc = None;
            let mut drop_guard = None;
            let mut rx_to_spawn = None;
            let mut changed = false;

            let bus = app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                if let Some(svc) = started_svc {
                    if runtime.clipboard_service().is_none() {
                        runtime.set_clipboard_service(svc);
                        changed = true;
                    } else {
                        drop_svc = Some(svc);
                    }
                }
                if let Some((guard, rx)) = started_watcher {
                    if !runtime.has_clipboard_watcher() {
                        runtime.set_clipboard_watcher_guard(guard);
                        rx_to_spawn = Some(rx);
                        changed = true;
                    } else {
                        drop_guard = Some(guard);
                    }
                }
                runtime.event_bus()
            });

            if let Some(rx) = rx_to_spawn {
                clipboard_loop::spawn_clipboard_loop(rx, bus.clone(), app_cx);
            }
            if changed {
                bus.publish_event(StateEvent::ServicesChanged);
            }
            (drop_svc, drop_guard)
        });

        drop_off_thread((discard_svc, discard_guard), cx);
    })
    .detach();
}

/// Lazily initializes `StickyNoteService` (reusing or opening `PluginsDb`) off-thread.
pub(crate) fn spawn_ensure_sticky_note_service(cx: &mut AsyncApp) {
    let (need_service, existing_db, quitting) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (
            runtime.sticky_note_service().is_none(),
            runtime.plugins_db(),
            runtime.is_quitting(),
        )
    });
    if quitting || !need_service {
        return;
    }

    cx.spawn(async move |cx: &mut AsyncApp| {
        let opened = cx
            .background_executor()
            .spawn(async move {
                let db = match existing_db {
                    Some(db) => db,
                    None => PluginsDb::open_default().ok()?,
                };
                let svc = StickyNoteService::open_shared(db.clone()).ok()?;
                Some((db, svc))
            })
            .await;

        let Some((db, svc)) = opened else {
            return;
        };

        let discard = cx.update(|app_cx| {
            let (keep, bus) = {
                let runtime = app_cx.global::<AppRuntime>();
                let keep = !runtime.is_quitting()
                    && runtime.state().config().features().sticky_note()
                    && runtime.sticky_note_service().is_none();
                (keep, runtime.event_bus())
            };
            if !keep {
                return Some((db, svc));
            }
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                if runtime.plugins_db().is_none() {
                    runtime.set_plugins_db(db);
                }
                runtime.set_sticky_note_service(svc);
            });
            bus.publish_event(StateEvent::ServicesChanged);
            None
        });
        drop_off_thread(discard, cx);
    })
    .detach();
}

/// Lazily initializes `StickerBoardService` (reusing or opening `PluginsDb`) off-thread.
pub(crate) fn spawn_ensure_sticker_board_service(cx: &mut AsyncApp) {
    let (need_service, existing_db, quitting) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (
            runtime.sticker_board_service().is_none(),
            runtime.plugins_db(),
            runtime.is_quitting(),
        )
    });
    if quitting || !need_service {
        return;
    }

    cx.spawn(async move |cx: &mut AsyncApp| {
        let opened = cx
            .background_executor()
            .spawn(async move {
                let db = match existing_db {
                    Some(db) => db,
                    None => PluginsDb::open_default().ok()?,
                };
                let svc = StickerBoardService::open_shared(db.clone()).ok()?;
                Some((db, svc))
            })
            .await;

        let Some((db, svc)) = opened else {
            return;
        };

        let discard = cx.update(|app_cx| {
            let (keep, bus) = {
                let runtime = app_cx.global::<AppRuntime>();
                let keep = !runtime.is_quitting()
                    && runtime.state().config().features().sticker_board()
                    && runtime.sticker_board_service().is_none();
                (keep, runtime.event_bus())
            };
            if !keep {
                return Some((db, svc));
            }
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                if runtime.plugins_db().is_none() {
                    runtime.set_plugins_db(db);
                }
                runtime.set_sticker_board_service(svc);
            });
            bus.publish_event(StateEvent::ServicesChanged);
            None
        });
        drop_off_thread(discard, cx);
    })
    .detach();
}

/// Lazily initializes `LauncherService`, `EverythingClient`, and Start Menu indexing off-thread.
pub(crate) fn spawn_ensure_launcher_service(cx: &mut AsyncApp) {
    let (need_launcher, need_everything, need_index, existing_launcher, quitting) =
        cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                let existing_launcher = runtime.launcher_service();
                let need_launcher = existing_launcher.is_none();
                let need_everything = runtime.everything_client().is_none();
                let need_index = runtime.mark_launcher_apps_indexing();
                (
                    need_launcher,
                    need_everything,
                    need_index,
                    existing_launcher,
                    runtime.is_quitting(),
                )
            })
        });
    if quitting || (!need_launcher && !need_everything && !need_index) {
        return;
    }

    cx.spawn(async move |cx: &mut AsyncApp| {
        let (created_launcher, created_everything) = cx
            .background_executor()
            .spawn(async move {
                let launcher = need_launcher.then(LauncherService::new);
                let everything = need_everything.then(start_everything_client).flatten();
                (launcher, everything)
            })
            .await;

        let (service_for_index, discard_launcher, discard_everything) = cx.update(|app_cx| {
            let enabled = {
                let runtime = app_cx.global::<AppRuntime>();
                !runtime.is_quitting() && runtime.state().config().features().launcher()
            };
            if !enabled {
                return (None, created_launcher, created_everything);
            }

            let mut drop_launcher = None;
            let mut drop_everything = None;
            let mut changed = false;

            let (svc_for_idx, bus) = app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                if let Some(svc) = created_launcher {
                    if runtime.launcher_service().is_none() {
                        runtime.set_launcher_service(svc);
                        changed = true;
                    } else {
                        drop_launcher = Some(svc);
                    }
                }
                if let Some(client) = created_everything {
                    if runtime.everything_client().is_none() {
                        runtime.set_everything_client(client);
                        changed = true;
                    } else {
                        drop_everything = Some(client);
                    }
                }
                (
                    runtime.launcher_service().or(existing_launcher),
                    runtime.event_bus(),
                )
            });

            if changed {
                bus.publish_event(StateEvent::ServicesChanged);
            }
            (svc_for_idx, drop_launcher, drop_everything)
        });

        drop_off_thread((discard_launcher, discard_everything), cx);

        if need_index && let Some(service) = service_for_index {
            cx.background_executor()
                .spawn(async move {
                    match service.refresh_app_index() {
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
    })
    .detach();
}

/// Lazily starts the pin-window tracker thread off the main GPUI thread.
pub(crate) fn spawn_ensure_pin_service(cx: &mut AsyncApp) {
    let (need_service, quitting) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (!runtime.has_pin_window_service(), runtime.is_quitting())
    });
    if quitting || !need_service {
        return;
    }

    cx.spawn(async move |cx: &mut AsyncApp| {
        let started = cx
            .background_executor()
            .spawn(async move {
                match start_pin_window_service() {
                    (Some(guard), Some(handle)) => Some((guard, handle)),
                    _ => None,
                }
            })
            .await;

        let Some((guard, handle)) = started else {
            return;
        };

        let discard = cx.update(|app_cx| {
            let keep = {
                let runtime = app_cx.global::<AppRuntime>();
                !runtime.is_quitting()
                    && runtime.state().config().features().pin_window()
                    && !runtime.has_pin_window_service()
            };
            if !keep {
                return Some((guard, handle));
            }
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.set_pin_window_service(guard, handle);
            });
            None
        });
        drop_off_thread(discard, cx);
    })
    .detach();
}

// ---------------------------------------------------------------------------
// True feature toggle-off teardown (drops services & joins threads off-thread)
// ---------------------------------------------------------------------------

pub(crate) fn spawn_stop_media_services(cx: &mut AsyncApp) {
    let (media, lyrics, bus) = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            let (m, l) = runtime.take_media_services();
            (m, l, runtime.event_bus())
        })
    });
    if media.is_some() || lyrics.is_some() {
        bus.publish_event(StateEvent::ServicesChanged);
        drop_off_thread((media, lyrics), cx);
    }
}

pub(crate) fn spawn_stop_blackhole_service(cx: &mut AsyncApp) {
    let (service, bus) = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            (runtime.take_blackhole_service(), runtime.event_bus())
        })
    });
    if service.is_some() {
        bus.publish_event(StateEvent::ServicesChanged);
        drop_off_thread(service, cx);
    }
}

pub(crate) fn spawn_stop_clipboard_services(cx: &mut AsyncApp) {
    let (service, guard, bus) = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            let (s, g) = runtime.take_clipboard_services();
            (s, g, runtime.event_bus())
        })
    });
    if service.is_some() || guard.is_some() {
        bus.publish_event(StateEvent::ServicesChanged);
        drop_off_thread((service, guard), cx);
    }
}

pub(crate) fn spawn_stop_sticky_note_service(cx: &mut AsyncApp) {
    let (service, db, bus) = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            let (s, d) = runtime.take_sticky_note_service();
            (s, d, runtime.event_bus())
        })
    });
    if service.is_some() || db.is_some() {
        bus.publish_event(StateEvent::ServicesChanged);
        drop_off_thread((service, db), cx);
    }
}

pub(crate) fn spawn_stop_sticker_board_service(cx: &mut AsyncApp) {
    let (service, db, bus) = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            let (s, d) = runtime.take_sticker_board_service();
            (s, d, runtime.event_bus())
        })
    });
    if service.is_some() || db.is_some() {
        bus.publish_event(StateEvent::ServicesChanged);
        drop_off_thread((service, db), cx);
    }
}

pub(crate) fn spawn_stop_launcher_services(cx: &mut AsyncApp) {
    let (launcher, everything, bus) = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            let (l, e) = runtime.take_launcher_services();
            (l, e, runtime.event_bus())
        })
    });
    if launcher.is_some() || everything.is_some() {
        bus.publish_event(StateEvent::ServicesChanged);
        drop_off_thread((launcher, everything), cx);
    }
}

/// Unpins all windows silently, then shuts down the pin-window tracker thread off the UI thread.
pub(crate) fn spawn_stop_pin_service(cx: &mut AsyncApp) {
    let (handle, guard) = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| runtime.take_pin_window_service())
    });
    if handle.is_none() && guard.is_none() {
        return;
    }
    cx.background_executor()
        .spawn(async move {
            if let Some(handle) = handle
                && let Err(err) = handle.unpin_all()
            {
                tracing::warn!(?err, "[pin-window] silent unpin_all before stop failed");
            }
            drop(guard);
        })
        .detach();
}

/// Synchronizes the loopback Agent HTTP server without blocking the GPUI main thread on `join()`.
pub(crate) fn spawn_sync_agent_server(enabled: bool, cx: &mut AsyncApp) {
    let (old_server, port_to_start, next_expiry, event_tx, bus) = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            let (old, port, expiry) = runtime.prepare_agent_server_sync(enabled);
            (
                old,
                port,
                expiry,
                runtime.agent_runtime.event_sender(),
                runtime.event_bus(),
            )
        })
    });
    agent_loop::reschedule_expiry(next_expiry, cx);

    if old_server.is_none() && port_to_start.is_none() {
        return;
    }

    cx.spawn(async move |cx: &mut AsyncApp| {
        let start_result = cx
            .background_executor()
            .spawn(async move {
                // Stop previous server before binding (handles port reuse / restart cleanly).
                if let Some(mut old) = old_server {
                    old.stop();
                }
                port_to_start.map(|port| {
                    let tx = event_tx;
                    (
                        port,
                        agent_status::AgentServer::start(port, move |event| {
                            let _ = tx.send(event);
                        }),
                    )
                })
            })
            .await;

        let Some((port, res)) = start_result else {
            return;
        };

        match res {
            Ok(server) => {
                let stale = cx.update(|app_cx| {
                    app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                        runtime.install_agent_server(server).err()
                    })
                });
                if let Some(mut stale_server) = stale {
                    cx.background_executor()
                        .spawn(async move {
                            stale_server.stop();
                        })
                        .detach();
                }
            }
            Err(err) => {
                tracing::warn!(?err, port, "[agent-status] failed to bind loopback server");
                bus.publish_event(StateEvent::SettingsToast {
                    is_error: true,
                    message: format!("Agent 监听启动失败：{err}"),
                });
            }
        }
    })
    .detach();
}

fn drop_off_thread<T: Send + 'static>(value: T, cx: &AsyncApp) {
    cx.background_executor()
        .spawn(async move {
            drop(value);
        })
        .detach();
}
