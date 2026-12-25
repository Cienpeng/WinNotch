use std::cell::RefCell;
use std::rc::Rc;

use anyhow::anyhow;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, BorrowAppContext as _, Bounds, Entity, Result,
    Task, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, point, size,
};
use win_platform::PlatformWindowHandle;

use crate::state::AppRuntime;
use crate::theme::{SETTINGS_HEIGHT, SETTINGS_WIDTH, window_px};
use crate::ui::settings::SettingsWindow;

const FALLBACK_DISPLAY_WIDTH: f32 = 1280.0;
const FALLBACK_DISPLAY_HEIGHT: f32 = 800.0;

/// Opens the single-instance centered `settings_win` on demand, or focuses it if already open.
pub(crate) async fn open_or_focus_settings(cx: &mut AsyncApp) {
    let (existing, platform_handle, ui_scale, dark_mode) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        let cfg = runtime.state().config();
        (
            runtime.settings_window(),
            runtime.settings_platform_handle(),
            cfg.ui_scale_factor(),
            cfg.dark_mode(),
        )
    });

    if let Some((handle, view)) = existing {
        let alive = cx.update(|app_cx| {
            handle
                .update(app_cx, |_, window, cx| {
                    window.activate_window();
                    view.read(cx).focus_handle().focus(window, cx);
                })
                .is_ok()
        });
        if alive {
            if let Some(hwnd) = platform_handle
                && let Err(err) = win_platform::focus_normal_window(hwnd)
            {
                tracing::warn!(?err, "failed to focus existing settings_win");
            }
            return;
        }
        cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.take_settings_window();
            });
        });
    }

    let open_task = cx.update(|app_cx| open_settings_window(ui_scale, app_cx));
    match open_task.await {
        Ok((handle, view)) => {
            let hwnd = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    runtime.set_settings_window(handle, view.clone());
                    runtime.settings_platform_handle()
                })
            });
            if let Some(hwnd) = hwnd {
                if let Err(err) = win_platform::configure_settings_window(hwnd, dark_mode) {
                    tracing::warn!(?err, "failed to configure settings_win DWM styling");
                }
                let w = SETTINGS_WIDTH * ui_scale;
                let h = SETTINGS_HEIGHT * ui_scale;
                if let Err(err) = win_platform::center_window_on_primary(hwnd, w, h) {
                    tracing::warn!(?err, "failed to center settings_win on primary monitor");
                }
                if let Err(err) = win_platform::focus_normal_window(hwnd) {
                    tracing::warn!(?err, "failed to focus newly opened settings_win");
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
        Err(err) => tracing::error!(?err, "failed to open settings_win"),
    }
}

/// Closes and destroys `settings_win`, releasing its window handle immediately.
pub(crate) fn close_settings(cx: &mut AsyncApp) {
    cx.update(|app_cx| {
        let existing = app_cx.global::<AppRuntime>().settings_window();
        if let Some((handle, view)) = existing {
            let _ = handle.update(app_cx, |_, window, cx| {
                view.update(cx, |v, cx| v.commit_pending_inputs(window, cx));
            });
        }
        let handle =
            app_cx.update_global::<AppRuntime, _>(|runtime, _| runtime.take_settings_window());
        if let Some(handle) = handle
            && let Err(err) = handle.update(app_cx, |_, window, _| window.remove_window())
        {
            tracing::warn!(?err, "failed to close settings_win");
        }
    });
}

fn open_settings_window(
    ui_scale: f32,
    cx: &mut App,
) -> Task<Result<(AnyWindowHandle, Entity<SettingsWindow>)>> {
    let bounds = settings_window_bounds(ui_scale, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::Normal,
        is_movable: true,
        is_resizable: false,
        is_minimizable: true,
        window_background: WindowBackgroundAppearance::Opaque,
        ..Default::default()
    };

    let built = Rc::new(RefCell::new(None));
    let window = cx.open_window(options, {
        let built = built.clone();
        move |window, cx| {
            register_settings_platform_handle(window, cx);
            window.set_window_title("WinNotch 设置");
            let view = cx.new(|cx| SettingsWindow::new(window, cx));
            let close_view = view.clone();
            window.on_window_should_close(cx, move |window, cx| {
                close_view.update(cx, |v, cx| v.commit_pending_inputs(window, cx));
                cx.update_global::<AppRuntime, _>(|runtime, _| {
                    runtime.take_settings_window();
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
            .ok_or_else(|| anyhow!("settings_win failed to construct SettingsWindow"))?;
        Ok((window.into(), view))
    })
}

fn register_settings_platform_handle(window: &Window, cx: &mut App) {
    match win_platform::handle_from_window(window) {
        Ok(hwnd) => {
            if let Err(err) = win_platform::apply_app_icon_to_hwnd(hwnd) {
                tracing::warn!(?err, "failed to apply embedded app icon to settings_win");
            }
            cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.set_settings_platform_handle(hwnd);
            });
            let _: PlatformWindowHandle = hwnd;
        }
        Err(err) => tracing::warn!(?err, "failed to extract settings_win platform handle"),
    }
}

fn settings_window_bounds(ui_scale: f32, cx: &App) -> Bounds<gpui_kit::Pixels> {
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

    let width = (SETTINGS_WIDTH * ui_scale).min(area_width).max(480.0);
    let height = (SETTINGS_HEIGHT * ui_scale).min(area_height).max(360.0);
    let x = origin_x + ((area_width - width) * 0.5).max(0.0);
    let y = origin_y + ((area_height - height) * 0.5).max(0.0);

    Bounds::new(
        point(window_px(x), window_px(y)),
        size(window_px(width), window_px(height)),
    )
}
