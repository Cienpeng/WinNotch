use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use core_state::StateEvent;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, BorrowAppContext as _, Bounds, Image,
    ImageFormat, WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind,
    WindowOptions, point, size,
};
use sticker_board::{
    STICKER_DEFAULT_MAX_EDGE, StickerItem, StickerSource, compute_initial_window_size,
};
use win_platform::PlatformWindowHandle;

use crate::state::AppRuntime;
use crate::theme::window_px;
use crate::ui::image_cache::{detect_image_format, downsample_if_needed};
use crate::ui::sticker_window::StickerWindowView;
use crate::windows::common::primary_visible_area;

const MAX_STICKER_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_STICKER_TEXTURE_SIDE_PX: u32 = 2560;

/// Toggles a floating reference window for `id`: closes it if open, otherwise loads & opens it.
pub(crate) async fn toggle_sticker_window(id: String, cx: &mut AsyncApp) {
    let existing = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| runtime.take_sticker_window(&id))
    });
    if let Some(handle) = existing {
        close_handle_and_notify(handle, cx);
        return;
    }
    open_sticker_window_inner(id, cx).await;
}

/// Opens a floating reference window for `id`, or brings it to front if already open.
pub(crate) async fn open_sticker_window(id: String, cx: &mut AsyncApp) {
    let existing = cx.update(|app_cx| app_cx.global::<AppRuntime>().sticker_window(&id));
    if let Some(handle) = existing {
        let hwnd = cx.update(|app_cx| {
            handle
                .update(app_cx, |_, window, _| {
                    win_platform::handle_from_window(window).ok()
                })
                .ok()
                .flatten()
        });
        if let Some(hwnd) = hwnd {
            let _ = win_platform::show_and_focus_window(hwnd);
        }
        return;
    }
    open_sticker_window_inner(id, cx).await;
}

async fn open_sticker_window_inner(id: String, cx: &mut AsyncApp) {
    let (allowed, service) = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            if runtime.is_quitting() || !runtime.state().config().features().sticker_board() {
                return (false, None);
            }
            if !runtime.begin_opening_sticker(&id) {
                return (false, None);
            }
            (true, runtime.sticker_board_service())
        })
    });
    if !allowed {
        return;
    }
    let Some(service) = service else {
        clear_opening_sticker(&id, cx);
        return;
    };

    let lookup_id = id.clone();
    let item = cx
        .background_executor()
        .spawn(async move { service.get(&lookup_id) })
        .await;
    let Ok(Some(item)) = item else {
        clear_opening_sticker(&id, cx);
        return;
    };

    let loaded = cx
        .background_executor()
        .spawn(async move { load_sticker_image_payload(item) })
        .await;
    let Some((item, format, bytes)) = loaded else {
        clear_opening_sticker(&id, cx);
        return;
    };

    let image = Arc::new(Image::from_bytes(format, bytes));
    let (win_w, win_h) =
        compute_initial_window_size(item.width, item.height, STICKER_DEFAULT_MAX_EDGE);
    let long_edge = win_w.max(win_h);
    let sticker_id = item.id.clone();
    let captured_hwnd = Rc::new(Cell::new(0_isize));

    let open_task = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        if runtime.is_quitting()
            || !runtime.state().config().features().sticker_board()
            || runtime.is_sticker_open(&id)
        {
            return None;
        }
        let open_count = runtime.open_sticker_count();
        let bounds = centered_sticker_bounds(win_w, win_h, open_count, app_cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::PopUp,
            is_movable: true,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            window_decorations: Some(WindowDecorations::Client),
            ..Default::default()
        };
        let hwnd_out = captured_hwnd.clone();
        Some(app_cx.open_window(options, move |window, cx| {
            let hwnd = win_platform::handle_from_window(window)
                .map(|h| h.raw())
                .unwrap_or(0);
            hwnd_out.set(hwnd);
            let uses_direct_comp = hwnd != 0 && win_platform::is_direct_composition_window(hwnd);
            let close_id = sticker_id.clone();
            window.on_window_should_close(cx, move |_, cx| {
                let bus = cx.update_global::<AppRuntime, _>(|runtime, _| {
                    runtime.take_sticker_window(&close_id);
                    runtime.event_bus()
                });
                bus.publish_event(StateEvent::StickerWindowsChanged);
                true
            });
            cx.new(|cx| {
                StickerWindowView::new(
                    sticker_id.clone(),
                    image,
                    (item.width, item.height),
                    long_edge,
                    hwnd,
                    uses_direct_comp,
                    cx,
                )
            })
        }))
    });

    let Some(open_task) = open_task else {
        clear_opening_sticker(&id, cx);
        return;
    };

    match open_task.await {
        Ok(window_handle) => {
            let any_handle: AnyWindowHandle = window_handle.into();
            let raw_hwnd = captured_hwnd.get();
            let should_keep = cx.update(|app_cx| {
                let runtime = app_cx.global::<AppRuntime>();
                !runtime.is_quitting() && runtime.state().config().features().sticker_board()
            });
            if !should_keep {
                clear_opening_sticker(&id, cx);
                cx.update(|app_cx| {
                    let _ = any_handle.update(app_cx, |_, window, _| window.remove_window());
                });
                return;
            }

            // Apply Win32 borderless/topmost/layered styles (`SWP_FRAMECHANGED`) and show
            // strictly outside any GPUI `App` borrow to prevent re-entrant borrow panics.
            if raw_hwnd != 0 {
                win_platform::configure_sticker_window(raw_hwnd);
                let _ = win_platform::show_and_focus_window(PlatformWindowHandle::new(raw_hwnd));
            }

            cx.update(|app_cx| {
                let prev_and_bus = app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    let prev = runtime.take_sticker_window(&id);
                    runtime.insert_sticker_window(id, any_handle);
                    (prev, runtime.event_bus())
                });
                if let Some(prev) = prev_and_bus.0 {
                    let _ = prev.update(app_cx, |_, window, _| window.remove_window());
                }
                let _ = window_handle.update(app_cx, |view, window, cx| {
                    let focus = view.focus_handle();
                    focus.focus(window, cx);
                    window.bounds_changed(cx);
                });
                prev_and_bus
                    .1
                    .publish_event(StateEvent::StickerWindowsChanged);
            });
        }
        Err(err) => {
            clear_opening_sticker(&id, cx);
            tracing::warn!(?err, "[sticker-win] failed to open floating sticker window");
        }
    }
}

fn clear_opening_sticker(id: &str, cx: &mut AsyncApp) {
    cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            runtime.finish_opening_sticker(id);
        });
    });
}

/// Closes a single floating sticker window by `id` if currently open.
pub(crate) fn close_sticker_window(id: &str, cx: &mut AsyncApp) {
    let handle = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| runtime.take_sticker_window(id))
    });
    if let Some(handle) = handle {
        close_handle_and_notify(handle, cx);
    }
}

/// Closes every open floating sticker window immediately and notifies subscribers.
pub(crate) fn close_all_sticker_windows(cx: &mut AsyncApp) {
    let handles = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| runtime.take_all_sticker_windows())
    });
    if handles.is_empty() {
        return;
    }
    cx.update(|app_cx| {
        for handle in handles {
            let _ = handle.update(app_cx, |_, window, _| window.remove_window());
        }
        app_cx
            .global::<AppRuntime>()
            .event_bus()
            .publish_event(StateEvent::StickerWindowsChanged);
    });
}

fn close_handle_and_notify(handle: AnyWindowHandle, cx: &mut AsyncApp) {
    cx.update(|app_cx| {
        let _ = handle.update(app_cx, |_, window, _| window.remove_window());
        app_cx
            .global::<AppRuntime>()
            .event_bus()
            .publish_event(StateEvent::StickerWindowsChanged);
    });
}

fn load_sticker_image_payload(item: StickerItem) -> Option<(StickerItem, ImageFormat, Vec<u8>)> {
    let (format, bytes) = match &item.source {
        StickerSource::FilePath(path) => {
            let meta = std::fs::metadata(path).ok()?;
            if meta.len() == 0 || meta.len() > MAX_STICKER_FILE_BYTES {
                return None;
            }
            let bytes = std::fs::read(path).ok()?;
            let format = detect_image_format(&bytes)?;
            downsample_if_needed(format, bytes, MAX_STICKER_TEXTURE_SIDE_PX)
        }
        StickerSource::MemoryPng(bytes) => {
            if bytes.is_empty() || bytes.len() as u64 > MAX_STICKER_FILE_BYTES {
                return None;
            }
            downsample_if_needed(
                ImageFormat::Png,
                bytes.as_ref().clone(),
                MAX_STICKER_TEXTURE_SIDE_PX,
            )
        }
    };
    (!bytes.is_empty()).then_some((item, format, bytes))
}

fn centered_sticker_bounds(
    width: f32,
    height: f32,
    cascade_index: usize,
    cx: &App,
) -> Bounds<gpui_kit::Pixels> {
    let (origin_x, origin_y, area_width, area_height) = primary_visible_area(cx);

    let offset = ((cascade_index % 6) as f32) * 24.0;
    let x =
        origin_x + ((area_width - width) * 0.5 + offset).clamp(0.0, (area_width - width).max(0.0));
    let y = origin_y
        + ((area_height - height) * 0.5 + offset).clamp(0.0, (area_height - height).max(0.0));

    Bounds::new(
        point(window_px(x), window_px(y)),
        size(window_px(width), window_px(height)),
    )
}
