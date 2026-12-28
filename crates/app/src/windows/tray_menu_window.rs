use std::time::{Duration, Instant};

use core_state::AppCommand;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, BorrowAppContext as _, Bounds, Entity, Result,
    Styled as _, Task, WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind,
    WindowOptions, point, size, transparent_black,
};
use win_platform::PlatformWindowHandle;

use crate::state::AppRuntime;
use crate::theme::window_px;
use crate::ui::tray_menu::{TrayMenuView, tray_menu_layout};
use crate::windows::common::{
    TRAY_MENU_IDLE_TEARDOWN_DELAY, destroy_slot_now, open_window_with_view,
    register_window_platform_handle, schedule_idle_teardown,
};

const LEFT_CLICK_TOGGLE_COOLDOWN: Duration = Duration::from_millis(280);

/// Shows (or lazily creates) the custom rounded white tray popup menu anchored near `(cursor_x, cursor_y)`.
pub(crate) async fn show_tray_menu(
    cursor_x: i32,
    cursor_y: i32,
    from_left_click: bool,
    cx: &mut AsyncApp,
) {
    let (existing, platform_handle, was_open, recently_closed) = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            let recently_closed = runtime
                .tray_menu_last_hidden()
                .is_some_and(|t| t.elapsed() < LEFT_CLICK_TOGGLE_COOLDOWN);
            let was_open = runtime.is_tray_menu_open();
            if !(from_left_click && (was_open || recently_closed)) {
                runtime.tray_menu_slot_mut().cancel_teardown();
            }
            let slot = runtime.tray_menu_slot();
            (slot.get(), slot.platform(), was_open, recently_closed)
        })
    });

    if from_left_click && (was_open || recently_closed) {
        if was_open {
            hide_tray_menu(cx);
        }
        return;
    }

    // Reuse existing window only if its GPUI handle & Win32 HWND are still alive.
    if let Some((handle, view)) = existing {
        let alive = cx.update(|app_cx| handle.update(app_cx, |_, _, _| ()).is_ok());
        if alive
            && let Some(submenu_on_right) =
                present_tray_menu_hwnd(platform_handle, cursor_x, cursor_y)
        {
            let updated = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    runtime.set_tray_menu_open(true, None);
                });
                handle
                    .update(app_cx, |_, window, cx| {
                        view.update(cx, |v, cx| {
                            v.on_shown(submenu_on_right, platform_handle, window, cx)
                        });
                        window.bounds_changed(cx);
                    })
                    .is_ok()
            });
            if updated {
                return;
            }
        }
        cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.set_tray_menu_open(false, None);
                runtime.tray_menu_slot_mut().take();
            });
        });
    }

    let open_task = cx.update(|app_cx| open_tray_menu_window(cursor_x, cursor_y, app_cx));
    match open_task.await {
        Ok((handle, view)) => {
            let (hwnd, quitting) = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    let quitting = runtime.is_quitting();
                    if !quitting {
                        runtime.tray_menu_slot_mut().set(handle, view.clone());
                    } else {
                        runtime.tray_menu_slot_mut().take();
                    }
                    (runtime.tray_menu_slot().platform(), quitting)
                })
            });
            if quitting {
                cx.update(|app_cx| {
                    let _ = handle.update(app_cx, |_, window, _| window.remove_window());
                });
                return;
            }
            if let Some(hwnd) = hwnd
                && let Err(err) = win_platform::configure_launcher_window(hwnd)
            {
                tracing::warn!(?err, "failed to configure tray_menu_win HWND styles");
            }
            let submenu_on_right =
                present_tray_menu_hwnd(hwnd, cursor_x, cursor_y).unwrap_or(false);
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
        Err(err) => tracing::error!(?err, "failed to open tray_menu_win"),
    }
}

fn present_tray_menu_hwnd(
    hwnd: Option<PlatformWindowHandle>,
    cursor_x: i32,
    cursor_y: i32,
) -> Option<bool> {
    let Some(hwnd) = hwnd else {
        return Some(false);
    };
    let mut submenu_on_right = false;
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
    match win_platform::show_and_focus_window(hwnd) {
        Ok(()) => Some(submenu_on_right),
        Err(err) => {
            tracing::warn!(?err, "failed to show and focus tray_menu_win");
            None
        }
    }
}

/// Hides the custom tray popup menu and schedules idle delayed teardown to reclaim RAM/VRAM.
pub(crate) fn hide_tray_menu(cx: &mut AsyncApp) {
    let (existing, platform_handle, was_open) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        let slot = runtime.tray_menu_slot();
        (slot.get(), slot.platform(), runtime.is_tray_menu_open())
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

    if let Some(hwnd) = platform_handle {
        if let Err(err) = win_platform::set_window_visible(hwnd, false) {
            tracing::warn!(?err, "failed to hide tray_menu_win");
        }
        schedule_idle_teardown(
            "tray_menu_win",
            TRAY_MENU_IDLE_TEARDOWN_DELAY,
            AppRuntime::tray_menu_slot_mut,
            AppRuntime::is_tray_menu_open,
            cx,
        );
    } else {
        destroy_tray_menu_now(cx);
    }
}

/// Immediately destroys `tray_menu_win` (used on Quit).
pub(crate) fn destroy_tray_menu_now(cx: &mut AsyncApp) {
    cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            runtime.set_tray_menu_open(false, None);
        });
    });
    destroy_slot_now("tray_menu_win", AppRuntime::tray_menu_slot_mut, cx);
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

    open_window_with_view(options, "tray_menu_win", cx, move |window, cx| {
        window.set_background_appearance(WindowBackgroundAppearance::Transparent);
        register_window_platform_handle(
            window,
            "tray_menu_win",
            false,
            |runtime, hwnd| runtime.tray_menu_slot_mut().set_platform(hwnd),
            cx,
        );
        window.on_window_should_close(cx, move |_, cx| {
            let (allow_close, bus) = {
                let runtime = cx.global::<AppRuntime>();
                (
                    runtime.is_quitting() || !runtime.tray_menu_slot().has_window(),
                    runtime.event_bus(),
                )
            };
            if allow_close {
                return true;
            }
            if let Err(err) = bus.send_command(AppCommand::HideTrayMenu) {
                tracing::warn!(?err, "failed to hide tray_menu_win on WM_CLOSE");
            }
            false
        });
        let view = cx.new(|cx| TrayMenuView::new(window, cx));
        let root = cx
            .new(|cx| gpui_kit::base::Root::new(view.clone(), window, cx).bg(transparent_black()));
        (view, root)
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
