use std::cell::RefCell;
use std::rc::Rc;

use anyhow::anyhow;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, BorrowAppContext as _, Bounds, Entity, Result,
    Styled as _, Task, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowKind, WindowOptions, point, size, transparent_black,
};
use win_platform::PlatformWindowHandle;

use crate::state::AppRuntime;
use crate::theme::{
    LAUNCHER_COMPACT_HEIGHT, LAUNCHER_HEIGHT, LAUNCHER_TOP_RATIO, LAUNCHER_WIDTH, window_px,
};
use crate::ui::launcher::LauncherView;

const FALLBACK_DISPLAY_WIDTH: f32 = 1280.0;
const FALLBACK_DISPLAY_HEIGHT: f32 = 800.0;

/// Pre-creates the centered fully transparent floating `launcher_win`, hidden by default.
pub(crate) fn open_launcher_window(
    show: bool,
    cx: &mut App,
) -> Task<Result<(AnyWindowHandle, Entity<LauncherView>)>> {
    let ui_scale = cx.global::<AppRuntime>().state().config().ui_scale_factor();
    let bounds = launcher_window_bounds(ui_scale, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: show,
        show,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        // Use Server so gpui-component's WindowBorder plugin does not paint a rectangular border
        // over the transparent shadow margins; Win32 strip_native_chrome removes native chrome.
        window_decorations: Some(WindowDecorations::Server),
        ..Default::default()
    };

    let built = Rc::new(RefCell::new(None));
    let window = cx.open_window(options, {
        let built = built.clone();
        move |window, cx| {
            window.set_background_appearance(WindowBackgroundAppearance::Transparent);
            configure_launcher_platform(window, cx);
            let view = cx.new(|cx| LauncherView::new(window, cx));
            *built.borrow_mut() = Some(view.clone());
            cx.new(|cx| gpui_kit::base::Root::new(view, window, cx).bg(transparent_black()))
        }
    });

    cx.spawn(async move |_| {
        let window = window.await?;
        let view = built
            .borrow_mut()
            .take()
            .ok_or_else(|| anyhow!("launcher_win failed to construct LauncherView"))?;
        Ok((window.into(), view))
    })
}

/// Applies shadowless transparent topmost styles to `launcher_win` **outside** any GPUI `App` borrow.
pub(crate) fn apply_launcher_platform(hwnd: PlatformWindowHandle) {
    if let Err(err) = win_platform::configure_launcher_window(hwnd) {
        tracing::warn!(?err, "failed to configure launcher_win HWND styles");
    }
}

/// Centers, shows, and grabs foreground focus for `launcher_win` cleanly outside `App` borrows.
pub(crate) async fn show_launcher(cx: &mut AsyncApp) {
    let (existing, platform_handle, ui_scale) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (
            runtime.launcher_window(),
            runtime.launcher_platform_handle(),
            runtime.state().config().ui_scale_factor(),
        )
    });

    let (handle, view, hwnd) = match existing {
        Some((handle, view)) => (handle, view, platform_handle),
        None => {
            let open_task = cx.update(|app_cx| open_launcher_window(false, app_cx));
            match open_task.await {
                Ok((handle, view)) => {
                    let hwnd = cx.update(|app_cx| {
                        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                            runtime.set_launcher_window(handle, view.clone());
                            runtime.launcher_platform_handle()
                        })
                    });
                    if let Some(hwnd) = hwnd {
                        apply_launcher_platform(hwnd);
                    }
                    (handle, view, hwnd)
                }
                Err(err) => {
                    tracing::error!(?err, "failed to open launcher_win");
                    return;
                }
            }
        }
    };

    if let Some(hwnd) = hwnd {
        if let Err(err) = win_platform::dock_launcher_center(
            hwnd,
            LAUNCHER_WIDTH * ui_scale,
            LAUNCHER_COMPACT_HEIGHT * ui_scale,
            LAUNCHER_TOP_RATIO,
        ) {
            tracing::warn!(?err, "failed to position launcher_win");
        }
        if let Err(err) = win_platform::reapply_launcher_dwm_no_shadow(hwnd) {
            tracing::warn!(
                ?err,
                "failed to reapply launcher_win DWM no-shadow attributes"
            );
        }
        if let Err(err) = win_platform::show_and_focus_window(hwnd) {
            tracing::warn!(?err, "failed to show and focus launcher_win");
        }
    }

    cx.update(|app_cx| {
        let _ = handle.update(app_cx, |_, window, cx| {
            view.update(cx, |v, cx| v.on_shown(ui_scale, window, cx));
            window.bounds_changed(cx);
        });
    });
}

/// Resizes `launcher_win` between compact input-only and expanded results heights outside `App` borrows.
pub(crate) fn resize_launcher(cx: &mut AsyncApp, expanded: bool) {
    let (existing, platform_handle, ui_scale) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (
            runtime.launcher_window(),
            runtime.launcher_platform_handle(),
            runtime.state().config().ui_scale_factor(),
        )
    });

    if let Some(hwnd) = platform_handle {
        let target_h = if expanded {
            LAUNCHER_HEIGHT
        } else {
            LAUNCHER_COMPACT_HEIGHT
        } * ui_scale;
        if let Err(err) =
            win_platform::resize_launcher_height(hwnd, LAUNCHER_WIDTH * ui_scale, target_h)
        {
            tracing::warn!(?err, expanded, "failed to resize launcher_win");
        }
    }

    if let Some((handle, _)) = existing {
        cx.update(|app_cx| {
            let _ = handle.update(app_cx, |_, window, cx| {
                window.bounds_changed(cx);
            });
        });
    }
}

/// Clears launcher input/state and hides `launcher_win` cleanly outside `App` borrows.
pub(crate) fn hide_launcher(cx: &mut AsyncApp) {
    let (existing, platform_handle) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (
            runtime.launcher_window(),
            runtime.launcher_platform_handle(),
        )
    });

    if let Some((handle, view)) = existing {
        cx.update(|app_cx| {
            let _ = handle.update(app_cx, |_, window, cx| {
                view.update(cx, |v, cx| v.on_hidden(window, cx));
            });
        });
    }

    if let Some(hwnd) = platform_handle
        && let Err(err) = win_platform::set_window_visible(hwnd, false)
    {
        tracing::warn!(?err, "failed to hide launcher_win");
    }
}

fn configure_launcher_platform(window: &Window, cx: &mut App) {
    match win_platform::handle_from_window(window) {
        Ok(hwnd) => {
            cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.set_launcher_platform_handle(hwnd);
            });
        }
        Err(err) => tracing::warn!(?err, "failed to extract launcher_win platform handle"),
    }
}

fn launcher_window_bounds(ui_scale: f32, cx: &App) -> Bounds<gpui_kit::Pixels> {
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

    let width = (LAUNCHER_WIDTH * ui_scale).min(area_width).max(320.0);
    let height = (LAUNCHER_COMPACT_HEIGHT * ui_scale)
        .min(area_height)
        .max(48.0);
    let x = origin_x + ((area_width - width) * 0.5).max(0.0);
    let y = origin_y + (area_height * LAUNCHER_TOP_RATIO).max(0.0);

    Bounds::new(
        point(window_px(x), window_px(y)),
        size(window_px(width), window_px(height)),
    )
}
