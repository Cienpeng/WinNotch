use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use anyhow::anyhow;
use core_state::SidebarTab;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, BorrowAppContext as _, Bounds, Entity, Result,
    Styled as _, Task, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowKind, WindowOptions, point, size, transparent_black,
};

use crate::state::AppRuntime;
use crate::theme::{SIDEBAR_HEIGHT_RATIO, SIDEBAR_WIDTH, window_px};
use crate::ui::sidebar::SidebarView;
use win_platform::PlatformWindowHandle;

const FALLBACK_DISPLAY_WIDTH: f32 = 1280.0;
const FALLBACK_DISPLAY_HEIGHT: f32 = 800.0;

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

    let built = Rc::new(RefCell::new(None));
    let window = cx.open_window(options, {
        let built = built.clone();
        move |window, cx| {
            window.set_background_appearance(WindowBackgroundAppearance::Blurred);
            configure_sidebar_platform(window, cx);
            let view = cx.new(|cx| SidebarView::new(initial_tab, window, cx));
            *built.borrow_mut() = Some(view.clone());
            cx.new(|cx| gpui_kit::base::Root::new(view, window, cx).bg(transparent_black()))
        }
    });

    cx.spawn(async move |_| {
        let window = window.await?;
        let view = built
            .borrow_mut()
            .take()
            .ok_or_else(|| anyhow!("sidebar_win failed to construct SidebarView"))?;
        Ok((window.into(), view))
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

/// Hides `sidebar_win` cleanly so rendering stays suspended while keeping state alive.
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
    let existing = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (runtime.sidebar_window(), runtime.sidebar_platform_handle())
    });
    if let (Some((handle, view)), platform_handle) = existing {
        if let Some(hwnd) = platform_handle {
            if dock_and_show_sidebar(hwnd) {
                cx.update(|app_cx| {
                    let _ = handle.update(app_cx, |_, window, cx| {
                        window.activate_window();
                        if let Some(tab) = target_tab {
                            view.update(cx, |sidebar, cx| sidebar.select_tab(tab, window, cx));
                        } else {
                            view.read(cx).active_focus_handle(cx).focus(window, cx);
                        }
                        window.bounds_changed(cx);
                    });
                });
                return;
            }
        } else if cx.update(|app_cx| {
            handle
                .update(app_cx, |_, window, cx| {
                    window.activate_window();
                    if let Some(tab) = target_tab {
                        view.update(cx, |sidebar, cx| sidebar.select_tab(tab, window, cx));
                    } else {
                        view.read(cx).active_focus_handle(cx).focus(window, cx);
                    }
                })
                .is_ok()
        }) {
            return;
        }
        cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.take_sidebar_window();
            });
        });
    }

    let open_task = cx.update(|app_cx| open_sidebar_window(false, target_tab, app_cx));
    match open_task.await {
        Ok((handle, view)) => {
            let (platform_handle, dark_mode) = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    runtime.set_sidebar_window(handle, view.clone());
                    (
                        runtime.sidebar_platform_handle(),
                        runtime.state().config().dark_mode(),
                    )
                })
            });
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
    show_sidebar(cx).await;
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

/// Suspends `sidebar_win` visibility without destroying the window entity.
pub(crate) fn hide_sidebar(cx: &mut AsyncApp) {
    let platform_handle =
        cx.update(|app_cx| app_cx.global::<AppRuntime>().sidebar_platform_handle());
    if let Some(hwnd) = platform_handle {
        hide_sidebar_window(hwnd);
        return;
    }
    cx.update(|app_cx| {
        let handle =
            app_cx.update_global::<AppRuntime, _>(|runtime, _| runtime.take_sidebar_window());
        if let Some(handle) = handle
            && let Err(err) = handle.update(app_cx, |_, window, _| window.remove_window())
        {
            tracing::warn!(?err, "failed to close hidden sidebar_win");
        }
    });
}

fn configure_sidebar_platform(window: &Window, cx: &mut App) {
    match win_platform::handle_from_window(window) {
        Ok(hwnd) => {
            cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.set_sidebar_platform_handle(hwnd);
            });
        }
        Err(err) => tracing::warn!(?err, "failed to extract sidebar_win platform handle"),
    }
}

fn sidebar_window_bounds(cx: &App) -> Bounds<gpui_kit::Pixels> {
    let (origin_x, origin_y, area_width, area_height) = cx
        .primary_display()
        .map(|display| {
            let bounds = display.visible_bounds();
            (
                bounds.origin.x.as_f32(),
                bounds.origin.y.as_f32(),
                bounds.size.width.as_f32(),
                bounds.size.height.as_f32(),
            )
        })
        .unwrap_or((0.0, 0.0, FALLBACK_DISPLAY_WIDTH, FALLBACK_DISPLAY_HEIGHT));

    let height = (area_height * SIDEBAR_HEIGHT_RATIO).round().max(1.0);
    let x = origin_x + (area_width - SIDEBAR_WIDTH).max(0.0);
    let y = origin_y + ((area_height - height) * 0.5).max(0.0);

    Bounds::new(
        point(window_px(x), window_px(y)),
        size(window_px(SIDEBAR_WIDTH), window_px(height)),
    )
}
