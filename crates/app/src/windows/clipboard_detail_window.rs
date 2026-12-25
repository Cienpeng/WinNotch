use std::cell::RefCell;
use std::rc::Rc;

use anyhow::anyhow;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, BorrowAppContext as _, Bounds, Entity, Result,
    Task, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, point, size,
};
use win_platform::PlatformWindowHandle;

use crate::state::AppRuntime;
use crate::theme::window_px;
use crate::ui::clipboard_detail_window::{
    CLIPBOARD_DETAIL_HEIGHT, CLIPBOARD_DETAIL_WIDTH, ClipboardDetailWindow,
};

const FALLBACK_DISPLAY_WIDTH: f32 = 1280.0;
const FALLBACK_DISPLAY_HEIGHT: f32 = 800.0;

/// Opens the single-instance centered `clipboard_detail_win`, or updates its text and focuses it.
pub(crate) async fn open_or_update_clipboard_detail(text: String, cx: &mut AsyncApp) {
    let (existing, platform_handle, dark_mode) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        (
            runtime.clipboard_detail_window(),
            runtime.clipboard_detail_platform_handle(),
            runtime.state().config().dark_mode(),
        )
    });

    if let Some((handle, view)) = existing {
        let next_text = text.clone();
        let alive = cx.update(|app_cx| {
            handle
                .update(app_cx, |_, window, cx| {
                    view.update(cx, |v, cx| v.set_text(next_text, cx));
                    window.activate_window();
                    view.read(cx).focus_handle().focus(window, cx);
                })
                .is_ok()
        });
        if alive {
            if let Some(hwnd) = platform_handle
                && let Err(err) = win_platform::focus_normal_window(hwnd)
            {
                tracing::warn!(?err, "failed to focus existing clipboard_detail_win");
            }
            return;
        }
        cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.take_clipboard_detail_window();
            });
        });
    }

    let open_task = cx.update(|app_cx| open_detail_window(text, app_cx));
    match open_task.await {
        Ok((handle, view)) => {
            let hwnd = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    runtime.set_clipboard_detail_window(handle, view.clone());
                    runtime.clipboard_detail_platform_handle()
                })
            });
            if let Some(hwnd) = hwnd {
                if let Err(err) = win_platform::configure_settings_window(hwnd, dark_mode) {
                    tracing::warn!(?err, "failed to style clipboard_detail_win");
                }
                if let Err(err) = win_platform::center_window_on_primary(
                    hwnd,
                    CLIPBOARD_DETAIL_WIDTH,
                    CLIPBOARD_DETAIL_HEIGHT,
                ) {
                    tracing::warn!(?err, "failed to center clipboard_detail_win");
                }
                if let Err(err) = win_platform::focus_normal_window(hwnd) {
                    tracing::warn!(?err, "failed to focus clipboard_detail_win");
                }
            }
            cx.update(|app_cx| {
                let _ = handle.update(app_cx, |_, window, cx| {
                    window.activate_window();
                    view.read(cx).focus_handle().focus(window, cx);
                    window.bounds_changed(cx);
                });
            });
        }
        Err(err) => tracing::error!(?err, "failed to open clipboard_detail_win"),
    }
}

/// Closes and destroys the single-instance clipboard detail preview window if open.
pub(crate) fn close_clipboard_detail(cx: &mut AsyncApp) {
    cx.update(|app_cx| {
        let handle = app_cx
            .update_global::<AppRuntime, _>(|runtime, _| runtime.take_clipboard_detail_window());
        if let Some(handle) = handle
            && let Err(err) = handle.update(app_cx, |_, window, _| window.remove_window())
        {
            tracing::warn!(?err, "failed to close clipboard_detail_win");
        }
    });
}

fn open_detail_window(
    text: String,
    cx: &mut App,
) -> Task<Result<(AnyWindowHandle, Entity<ClipboardDetailWindow>)>> {
    let bounds = detail_window_bounds(cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::Normal,
        is_movable: true,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Opaque,
        ..Default::default()
    };

    let built = Rc::new(RefCell::new(None));
    let window = cx.open_window(options, {
        let built = built.clone();
        move |window, cx| {
            register_detail_platform_handle(window, cx);
            window.set_window_title("文本详情 - WinNotch");
            let view = cx.new(|cx| ClipboardDetailWindow::new(text, cx));
            window.on_window_should_close(cx, move |_, cx| {
                cx.update_global::<AppRuntime, _>(|runtime, _| {
                    runtime.take_clipboard_detail_window();
                });
                true
            });
            *built.borrow_mut() = Some(view.clone());
            cx.new(|cx| gpui_kit::component::Root::new(view, window, cx))
        }
    });

    cx.spawn(async move |_| {
        let window = window.await?;
        let view = built
            .borrow_mut()
            .take()
            .ok_or_else(|| anyhow!("clipboard_detail_win failed to construct view"))?;
        Ok((window.into(), view))
    })
}

fn register_detail_platform_handle(window: &Window, cx: &mut App) {
    match win_platform::handle_from_window(window) {
        Ok(hwnd) => {
            if let Err(err) = win_platform::apply_app_icon_to_hwnd(hwnd) {
                tracing::warn!(?err, "failed to apply app icon to clipboard_detail_win");
            }
            cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.set_clipboard_detail_platform_handle(hwnd);
            });
            let _: PlatformWindowHandle = hwnd;
        }
        Err(err) => tracing::warn!(?err, "failed to extract clipboard_detail_win HWND"),
    }
}

fn detail_window_bounds(cx: &App) -> Bounds<gpui_kit::Pixels> {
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

    let width = CLIPBOARD_DETAIL_WIDTH.min(area_width).max(360.0);
    let height = CLIPBOARD_DETAIL_HEIGHT.min(area_height).max(280.0);
    let x = origin_x + ((area_width - width) * 0.5).max(0.0);
    let y = origin_y + ((area_height - height) * 0.5).max(0.0);

    Bounds::new(
        point(window_px(x), window_px(y)),
        size(window_px(width), window_px(height)),
    )
}
