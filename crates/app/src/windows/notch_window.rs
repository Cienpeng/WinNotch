use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, BorrowAppContext as _, Bounds, Result, Task, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind, WindowOptions, point,
    size,
};
use win_platform::{MonitorInfo, PhysicalRect, PlatformWindowHandle};

use crate::state::AppRuntime;
use crate::theme::{notch_canvas_size, window_px};
use crate::ui::notch::NotchView;

/// Opens the transparent, frameless top-center `notch_win` window and applies Win32 platform hooks.
///
/// Uses `App::open_window` directly rather than `gpui_kit::open_window` so `notch_win` bypasses
/// `gpui_component`'s opaque `Root` theme background and window border wrapper.
pub(crate) fn open_notch_window(cx: &mut App) -> Task<Result<AnyWindowHandle>> {
    let (canvas_w, canvas_h) = notch_canvas_size();
    let bounds = notch_window_bounds(canvas_w, canvas_h, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        window_decorations: Some(WindowDecorations::Client),
        ..Default::default()
    };

    let task = cx.open_window(options, move |window, cx| {
        window.set_background_appearance(WindowBackgroundAppearance::Transparent);
        configure_notch_platform(window, cx);
        cx.new(NotchView::new)
    });
    cx.spawn(async move |_| Ok(task.await?.into()))
}

/// Docks `notch_win` top-center (`y = monitor.top`) and returns its refreshed monitor & window rect.
///
/// Must be called **outside** any `App` borrow because `SetWindowPos` synchronously emits
/// `WM_SIZE` / `WM_MOVE` callbacks that re-enter GPUI's `App` context.
pub(crate) fn redock_notch_window(
    hwnd: PlatformWindowHandle,
) -> (Option<MonitorInfo>, Option<PhysicalRect>) {
    let (canvas_w, canvas_h) = notch_canvas_size();
    let monitor = match win_platform::dock_top_center(hwnd, canvas_w as u32, canvas_h as u32) {
        Ok(monitor) => Some(monitor),
        Err(err) => {
            tracing::warn!(?err, "failed to re-dock notch_win top-center");
            win_platform::monitor_for_window(hwnd)
                .or_else(|_| win_platform::primary_monitor())
                .ok()
        }
    };
    let rect = win_platform::window_physical_rect(hwnd).ok();
    (monitor, rect)
}

fn configure_notch_platform(window: &Window, cx: &mut App) {
    match win_platform::handle_from_window(window) {
        Ok(hwnd) => {
            if let Err(err) = win_platform::configure_notch_window(hwnd) {
                tracing::warn!(?err, "failed to configure notch_win HWND styles");
            }
            if let Err(err) = win_platform::set_click_through(hwnd, true) {
                tracing::warn!(?err, "failed to enable initial notch_win click-through");
            }
            let initial_monitor = win_platform::monitor_for_window(hwnd)
                .or_else(|_| win_platform::primary_monitor())
                .ok();
            let initial_rect = win_platform::window_physical_rect(hwnd).ok();
            cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.set_notch_platform_handle(hwnd);
                if let Some(monitor) = initial_monitor {
                    runtime.set_notch_monitor(monitor);
                }
                if let Some(rect) = initial_rect {
                    runtime.set_notch_window_rect(rect);
                }
            });
        }
        Err(err) => tracing::warn!(?err, "failed to extract notch_win platform handle"),
    }
}

fn notch_window_bounds(canvas_w: f32, canvas_h: f32, cx: &App) -> Bounds<gpui_kit::Pixels> {
    let (origin_x, origin_y, display_width) = cx
        .primary_display()
        .map(|display| {
            let bounds = display.bounds();
            (
                bounds.origin.x.as_f32(),
                bounds.origin.y.as_f32(),
                bounds.size.width.as_f32(),
            )
        })
        .unwrap_or((0.0, 0.0, canvas_w));

    let clamped_w = canvas_w.min(display_width.max(1.0));
    let x = origin_x + ((display_width - clamped_w) * 0.5).max(0.0);
    Bounds::new(
        point(window_px(x), window_px(origin_y)),
        size(window_px(clamped_w), window_px(canvas_h)),
    )
}
