use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::anyhow;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, BorrowAppContext as _, Bounds, Entity, Result,
    Styled as _, Task, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowKind, WindowOptions, point, size, transparent_black,
};
use win_platform::PlatformWindowHandle;

use crate::state::AppRuntime;
use crate::theme::window_px;
use crate::ui::tray_menu::{TrayMenuView, tray_menu_layout};

const LEFT_CLICK_TOGGLE_COOLDOWN: Duration = Duration::from_millis(280);

/// Shows (or lazily creates) the custom rounded white tray popup menu anchored near `(cursor_x, cursor_y)`.
pub(crate) async fn show_tray_menu(
    cursor_x: i32,
    cursor_y: i32,
    from_left_click: bool,
    cx: &mut AsyncApp,
) {
    let (existing, platform_handle, was_open, recently_closed) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        let recently_closed = runtime
            .tray_menu_last_hidden()
            .is_some_and(|t| t.elapsed() < LEFT_CLICK_TOGGLE_COOLDOWN);
        (
            runtime.tray_menu_window(),
            runtime.tray_menu_platform_handle(),
            runtime.is_tray_menu_open(),
            recently_closed,
        )
    });

    if from_left_click && (was_open || recently_closed) {
        if was_open {
            hide_tray_menu(cx);
        }
        return;
    }

    let (handle, view, hwnd) = match existing {
        Some((handle, view)) => (handle, view, platform_handle),
        None => {
            let open_task = cx.update(|app_cx| open_tray_menu_window(cursor_x, cursor_y, app_cx));
            match open_task.await {
                Ok((handle, view)) => {
                    let hwnd = cx.update(|app_cx| {
                        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                            runtime.set_tray_menu_window(handle, view.clone());
                            runtime.tray_menu_platform_handle()
                        })
                    });
                    if let Some(hwnd) = hwnd
                        && let Err(err) = win_platform::configure_launcher_window(hwnd)
                    {
                        tracing::warn!(?err, "failed to configure tray_menu_win HWND styles");
                    }
                    (handle, view, hwnd)
                }
                Err(err) => {
                    tracing::error!(?err, "failed to open tray_menu_win");
                    return;
                }
            }
        }
    };

    let mut submenu_on_right = false;
    if let Some(hwnd) = hwnd {
        match win_platform::position_tray_menu_popup(hwnd, cursor_x, cursor_y, tray_menu_layout()) {
            Ok(placement) => {
                submenu_on_right = placement.submenu_on_right();
            }
            Err(err) => {
                tracing::warn!(?err, "failed to position tray_menu_win");
            }
        }
        if let Err(err) = win_platform::reapply_launcher_dwm_no_shadow(hwnd) {
            tracing::warn!(
                ?err,
                "failed to reapply tray_menu_win DWM no-shadow attributes"
            );
        }
        if let Err(err) = win_platform::show_and_focus_window(hwnd) {
            tracing::warn!(?err, "failed to show and focus tray_menu_win");
        }
    }

    cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            runtime.set_tray_menu_open(true, None);
        });
        let _ = handle.update(app_cx, |_, window, cx| {
            view.update(cx, |v, cx| v.on_shown(submenu_on_right, hwnd, window, cx));
            window.bounds_changed(cx);
        });
    });
}

/// Hides the custom tray popup menu without destroying its backing GPUI window.
pub(crate) fn hide_tray_menu(cx: &mut AsyncApp) {
    let (existing, platform_handle, was_open) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (
            runtime.tray_menu_window(),
            runtime.tray_menu_platform_handle(),
            runtime.is_tray_menu_open(),
        )
    });

    if !was_open {
        return;
    }

    cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            runtime.set_tray_menu_open(false, Some(Instant::now()));
        });
        if let Some((handle, view)) = existing {
            let _ = handle.update(app_cx, |_, _, cx| {
                view.update(cx, |v, cx| v.on_hidden(cx));
            });
        }
    });

    if let Some(hwnd) = platform_handle
        && let Err(err) = win_platform::set_window_visible(hwnd, false)
    {
        tracing::warn!(?err, "failed to hide tray_menu_win");
    }
}

fn open_tray_menu_window(
    cursor_x: i32,
    cursor_y: i32,
    cx: &mut App,
) -> Task<Result<(AnyWindowHandle, Entity<TrayMenuView>)>> {
    let bounds = initial_tray_menu_bounds(cursor_x, cursor_y);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        window_decorations: Some(WindowDecorations::Server),
        ..Default::default()
    };

    let built = Rc::new(RefCell::new(None));
    let window = cx.open_window(options, {
        let built = built.clone();
        move |window, cx| {
            window.set_background_appearance(WindowBackgroundAppearance::Transparent);
            configure_tray_menu_platform(window, cx);
            let view = cx.new(|cx| TrayMenuView::new(window, cx));
            *built.borrow_mut() = Some(view.clone());
            cx.new(|cx| gpui_kit::base::Root::new(view, window, cx).bg(transparent_black()))
        }
    });

    cx.spawn(async move |_| {
        let window = window.await?;
        let view = built
            .borrow_mut()
            .take()
            .ok_or_else(|| anyhow!("tray_menu_win failed to construct TrayMenuView"))?;
        Ok((window.into(), view))
    })
}

fn initial_tray_menu_bounds(cursor_x: i32, cursor_y: i32) -> Bounds<gpui_kit::Pixels> {
    let layout = tray_menu_layout();
    let origin = win_platform::monitor_for_point(cursor_x, cursor_y)
        .or_else(|_| win_platform::primary_monitor())
        .map(|monitor| {
            let (rect, _) = monitor.tray_menu_popup_rect(cursor_x, cursor_y, layout);
            let scale = monitor.scale_factor.max(0.5);
            point(
                window_px(rect.x as f32 / scale),
                window_px(rect.y as f32 / scale),
            )
        })
        .unwrap_or_else(|_| point(window_px(0.0), window_px(0.0)));
    Bounds::new(
        origin,
        size(
            window_px(layout.canvas_width()),
            window_px(layout.canvas_height()),
        ),
    )
}

fn configure_tray_menu_platform(window: &Window, cx: &mut App) {
    match win_platform::handle_from_window(window) {
        Ok(hwnd) => {
            cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.set_tray_menu_platform_handle(hwnd);
            });
            let _: PlatformWindowHandle = hwnd;
        }
        Err(err) => tracing::warn!(?err, "failed to extract tray_menu_win platform handle"),
    }
}
