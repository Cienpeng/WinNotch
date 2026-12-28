use std::path::PathBuf;

use core_state::{AppCommand, SidebarTab};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, BorrowAppContext as _, Bounds, Entity, Result,
    Styled as _, Task, WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind,
    WindowOptions, point, size, transparent_black,
};
use win_platform::PlatformWindowHandle;

use crate::state::AppRuntime;
use crate::theme::{SIDEBAR_HEIGHT_RATIO, SIDEBAR_WIDTH, window_px};
use crate::ui::sidebar::SidebarView;
use crate::windows::common::{
    IDLE_TEARDOWN_DELAY, destroy_slot_now, open_window_with_view, primary_visible_area,
    register_window_platform_handle, schedule_idle_teardown,
};

/// Opens the right-docked native Acrylic `sidebar_win` window, optionally hidden at startup.
pub(crate) fn open_sidebar_window(
    show: bool,
    initial_tab: Option<SidebarTab>,
    cx: &mut App,
) -> Task<Result<(AnyWindowHandle, Entity<SidebarView>)>> {
    let bounds = sidebar_window_bounds(cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: show,
        show,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Blurred,
        window_decorations: Some(WindowDecorations::Client),
        ..Default::default()
    };

    open_window_with_view(options, "sidebar_win", cx, move |window, cx| {
        window.set_background_appearance(WindowBackgroundAppearance::Blurred);
        register_window_platform_handle(
            window,
            "sidebar_win",
            false,
            |runtime, hwnd| runtime.sidebar_slot_mut().set_platform(hwnd),
            cx,
        );
        window.on_window_should_close(cx, move |_, cx| {
            let (allow_close, bus) = {
                let runtime = cx.global::<AppRuntime>();
                (
                    runtime.is_quitting() || !runtime.sidebar_slot().has_window(),
                    runtime.event_bus(),
                )
            };
            if allow_close {
                return true;
            }
            if let Err(err) = bus.send_command(AppCommand::SetSidebarOpen(false)) {
                tracing::warn!(?err, "failed to hide sidebar_win on WM_CLOSE");
            }
            false
        });
        let view = cx.new(|cx| SidebarView::new(initial_tab, window, cx));
        let root = cx.new(|cx| {
            gpui_kit::base::Root::new(view.clone(), window, cx).bg(transparent_black())
        });
        (view, root)
    })
}

/// Configures `sidebar_win` styles without docking (caller invokes `dock_and_show_sidebar` once).
pub(crate) fn apply_sidebar_platform(hwnd: PlatformWindowHandle, dark_mode: bool) {
    if let Err(err) = win_platform::configure_sidebar_window(hwnd, dark_mode) {
        tracing::warn!(?err, "failed to configure sidebar_win HWND styles");
    }
}

/// Docks `sidebar_win` right-edge and reveals it without activating focus.
///
/// Must be called **outside** any `App` borrow so `WM_SIZE` / `WM_SHOWWINDOW` callbacks settle cleanly.
pub(crate) fn dock_and_show_sidebar(hwnd: PlatformWindowHandle) -> bool {
    if let Err(err) = win_platform::dock_right_edge(hwnd, SIDEBAR_WIDTH, SIDEBAR_HEIGHT_RATIO) {
        tracing::warn!(?err, "failed to dock sidebar_win right edge");
    }
    match win_platform::set_window_visible(hwnd, true) {
        Ok(()) => true,
        Err(err) => {
            tracing::warn!(?err, "failed to show sidebar_win without activation");
            false
        }
    }
}

/// Hides `sidebar_win` cleanly so rendering stays suspended while keeping state warm until teardown.
pub(crate) fn hide_sidebar_window(hwnd: PlatformWindowHandle) {
    if let Err(err) = win_platform::set_window_visible(hwnd, false) {
        tracing::warn!(?err, "failed to hide sidebar_win");
    }
}

/// Shows and focuses `sidebar_win`, opening and docking it if not yet constructed.
pub(crate) async fn show_sidebar(cx: &mut AsyncApp) {
    show_sidebar_with_tab(None, cx).await;
}

/// Opens `sidebar_win` directly to `tab`, switches to `tab` if another tab is active,
/// or hides `sidebar_win` when it is already open on `tab`.
pub(crate) async fn toggle_sidebar_tab(tab: SidebarTab, cx: &mut AsyncApp) {
    let should_close = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        if !tab.is_enabled(runtime.state().config().features()) {
            return None;
        }
        let is_open = runtime.state().is_sidebar_open();
        let same_tab = runtime
            .sidebar_window()
            .is_some_and(|(_, view)| view.read(app_cx).active_tab() == tab);
        Some(is_open && same_tab)
    });

    let Some(should_close) = should_close else {
        return;
    };

    if should_close {
        cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.set_sidebar_open_state(false);
            });
        });
        hide_sidebar(cx);
        return;
    }

    cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            runtime.set_sidebar_open_state(true);
        });
    });
    show_sidebar_with_tab(Some(tab), cx).await;
}

async fn show_sidebar_with_tab(target_tab: Option<SidebarTab>, cx: &mut AsyncApp) {
    let (existing, platform_handle, restored_tab) = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            runtime.sidebar_slot_mut().cancel_teardown();
            let slot = runtime.sidebar_slot();
            (slot.get(), slot.platform(), runtime.last_sidebar_tab())
        })
    });

    if let Some((handle, view)) = existing {
        let handle_alive = cx.update(|app_cx| handle.update(app_cx, |_, _, _| ()).is_ok());
        if handle_alive {
            let shown_ok = match platform_handle {
                Some(hwnd) => dock_and_show_sidebar(hwnd),
                None => true,
            };
            if shown_ok {
                let updated = cx.update(|app_cx| {
                    handle
                        .update(app_cx, |_, window, cx| {
                            window.activate_window();
                            if let Some(tab) = target_tab {
                                view.update(cx, |sidebar, cx| sidebar.select_tab(tab, window, cx));
                            } else {
                                view.update(cx, |sidebar, cx| {
                                    sidebar.ensure_active_tab(window, cx);
                                });
                                view.read(cx).active_focus_handle(cx).focus(window, cx);
                            }
                            window.bounds_changed(cx);
                        })
                        .is_ok()
                });
                if updated {
                    return;
                }
            }
        }
        cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.sidebar_slot_mut().take();
            });
        });
    }

    let initial_tab = target_tab.or(restored_tab);
    let open_task = cx.update(|app_cx| open_sidebar_window(false, initial_tab, app_cx));
    match open_task.await {
        Ok((handle, view)) => {
            let (platform_handle, dark_mode, still_open) = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    let still_open = !runtime.is_quitting() && runtime.state().is_sidebar_open();
                    if still_open {
                        runtime.sidebar_slot_mut().set(handle, view.clone());
                    } else {
                        runtime.sidebar_slot_mut().take();
                    }
                    (
                        runtime.sidebar_platform_handle(),
                        runtime.state().config().dark_mode(),
                        still_open,
                    )
                })
            });
            if !still_open {
                cx.update(|app_cx| {
                    let _ = handle.update(app_cx, |_, window, _| window.remove_window());
                });
                return;
            }
            if let Some(hwnd) = platform_handle {
                apply_sidebar_platform(hwnd, dark_mode);
                dock_and_show_sidebar(hwnd);
            }
            cx.update(|app_cx| {
                let _ = handle.update(app_cx, |_, window, cx| {
                    window.activate_window();
                    view.read(cx).active_focus_handle(cx).focus(window, cx);
                    window.bounds_changed(cx);
                });
            });
        }
        Err(err) => tracing::error!(?err, "failed to open sidebar_win"),
    }
}

/// Shows `sidebar_win`, switches to the File Lock Detective tab, and starts scanning `paths`.
pub(crate) async fn open_file_lock_with_paths(paths: Vec<PathBuf>, cx: &mut AsyncApp) {
    if paths.is_empty() {
        return;
    }
    show_sidebar_with_tab(Some(SidebarTab::FileLock), cx).await;
    let sidebar = cx.update(|app_cx| app_cx.global::<AppRuntime>().sidebar_window());
    if let Some((handle, view)) = sidebar {
        cx.update(|app_cx| {
            let _ = handle.update(app_cx, |_, _, cx| {
                view.update(cx, |sidebar, cx| {
                    sidebar.open_file_lock_targets(paths, cx);
                });
            });
        });
    }
}

/// Hides `sidebar_win`, flushes tab GPU/item caches, and schedules idle delayed teardown.
pub(crate) fn hide_sidebar(cx: &mut AsyncApp) {
    let (existing, platform_handle) = cx.update(|app_cx| {
        let existing = app_cx.global::<AppRuntime>().sidebar_window();
        let active_tab = existing
            .as_ref()
            .map(|(_, view)| view.read(app_cx).active_tab());
        let platform_handle = app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            if let Some(tab) = active_tab {
                runtime.set_last_sidebar_tab(tab);
            }
            runtime.sidebar_platform_handle()
        });
        (existing, platform_handle)
    });
    if let Some((handle, view)) = existing {
        cx.update(|app_cx| {
            let _ = handle.update(app_cx, |_, window, cx| {
                view.update(cx, |sidebar, cx| sidebar.on_hidden(window, cx));
            });
        });
    }
    if let Some(hwnd) = platform_handle {
        hide_sidebar_window(hwnd);
        schedule_idle_teardown(
            "sidebar_win",
            IDLE_TEARDOWN_DELAY,
            AppRuntime::sidebar_slot_mut,
            |runtime| runtime.state().is_sidebar_open(),
            cx,
        );
        return;
    }
    destroy_sidebar_now(cx);
}

/// Immediately destroys `sidebar_win` (used on Quit or when all sidebar features are disabled).
pub(crate) fn destroy_sidebar_now(cx: &mut AsyncApp) {
    destroy_slot_now("sidebar_win", AppRuntime::sidebar_slot_mut, cx);
}

fn sidebar_window_bounds(cx: &App) -> Bounds<gpui_kit::Pixels> {
    let (origin_x, origin_y, area_width, area_height) = primary_visible_area(cx);

    let height = (area_height * SIDEBAR_HEIGHT_RATIO).round().max(1.0);
    let x = origin_x + (area_width - SIDEBAR_WIDTH).max(0.0);
    let y = origin_y + ((area_height - height) * 0.5).max(0.0);

    Bounds::new(
        point(window_px(x), window_px(y)),
        size(window_px(SIDEBAR_WIDTH), window_px(height)),
    )
}
