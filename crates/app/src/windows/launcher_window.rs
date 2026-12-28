use core_state::AppCommand;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, BorrowAppContext as _, Bounds, Entity, Result,
    Styled as _, Task, WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind,
    WindowOptions, point, size, transparent_black,
};
use win_platform::PlatformWindowHandle;

use crate::state::AppRuntime;
use crate::theme::{
    LAUNCHER_COMPACT_HEIGHT, LAUNCHER_HEIGHT, LAUNCHER_TOP_RATIO, LAUNCHER_WIDTH, window_px,
};
use crate::ui::launcher::LauncherView;
use crate::windows::common::{
    IDLE_TEARDOWN_DELAY, destroy_slot_now, open_window_with_view, primary_visible_area,
    register_window_platform_handle, schedule_idle_teardown,
};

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

    open_window_with_view(options, "launcher_win", cx, move |window, cx| {
        window.set_background_appearance(WindowBackgroundAppearance::Transparent);
        register_window_platform_handle(
            window,
            "launcher_win",
            false,
            |runtime, hwnd| runtime.launcher_slot_mut().set_platform(hwnd),
            cx,
        );
        window.on_window_should_close(cx, move |_, cx| {
            let (allow_close, bus) = {
                let runtime = cx.global::<AppRuntime>();
                (
                    runtime.is_quitting() || !runtime.launcher_slot().has_window(),
                    runtime.event_bus(),
                )
            };
            if allow_close {
                return true;
            }
            if let Err(err) = bus.send_command(AppCommand::SetLauncherOpen(false)) {
                tracing::warn!(?err, "failed to hide launcher_win on WM_CLOSE");
            }
            false
        });
        let view = cx.new(|cx| LauncherView::new(window, cx));
        let root = cx.new(|cx| {
            gpui_kit::base::Root::new(view.clone(), window, cx).bg(transparent_black())
        });
        (view, root)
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
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            runtime.launcher_slot_mut().cancel_teardown();
            let slot = runtime.launcher_slot();
            (
                slot.get(),
                slot.platform(),
                runtime.state().config().ui_scale_factor(),
            )
        })
    });

    // Validate existing handle and recover cleanly if its underlying HWND died.
    if let Some((handle, view)) = existing {
        let alive = cx.update(|app_cx| handle.update(app_cx, |_, _, _| ()).is_ok());
        if alive {
            let shown_ok = present_launcher_hwnd(platform_handle, ui_scale);
            if shown_ok {
                let updated = cx.update(|app_cx| {
                    handle
                        .update(app_cx, |_, window, cx| {
                            view.update(cx, |v, cx| v.on_shown(ui_scale, window, cx));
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
                runtime.launcher_slot_mut().take();
            });
        });
    }

    let open_task = cx.update(|app_cx| open_launcher_window(false, app_cx));
    match open_task.await {
        Ok((handle, view)) => {
            let (hwnd, still_open) = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    let still_open = !runtime.is_quitting()
                        && runtime.state().config().features().launcher()
                        && runtime.state().is_launcher_open();
                    if still_open {
                        runtime.launcher_slot_mut().set(handle, view.clone());
                    } else {
                        runtime.launcher_slot_mut().take();
                    }
                    (runtime.launcher_slot().platform(), still_open)
                })
            });
            if !still_open {
                cx.update(|app_cx| {
                    let _ = handle.update(app_cx, |_, window, _| window.remove_window());
                });
                return;
            }
            if let Some(hwnd) = hwnd {
                apply_launcher_platform(hwnd);
            }
            present_launcher_hwnd(hwnd, ui_scale);
            cx.update(|app_cx| {
                let _ = handle.update(app_cx, |_, window, cx| {
                    view.update(cx, |v, cx| v.on_shown(ui_scale, window, cx));
                    window.bounds_changed(cx);
                });
            });
        }
        Err(err) => tracing::error!(?err, "failed to open launcher_win"),
    }
}

fn present_launcher_hwnd(hwnd: Option<PlatformWindowHandle>, ui_scale: f32) -> bool {
    let Some(hwnd) = hwnd else {
        return true;
    };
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
    match win_platform::show_and_focus_window(hwnd) {
        Ok(()) => true,
        Err(err) => {
            tracing::warn!(?err, "failed to show and focus launcher_win");
            false
        }
    }
}

/// Resizes `launcher_win` between compact input-only and expanded results heights outside `App` borrows.
pub(crate) fn resize_launcher(cx: &mut AsyncApp, expanded: bool) {
    let (existing, platform_handle, ui_scale) = cx.update(|app_cx| {
        let runtime = app_cx.global::<AppRuntime>();
        let slot = runtime.launcher_slot();
        (
            slot.get(),
            slot.platform(),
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

/// Clears launcher input/state, hides `launcher_win`, and schedules idle delayed teardown.
pub(crate) fn hide_launcher(cx: &mut AsyncApp) {
    let (existing, platform_handle) = cx.update(|app_cx| {
        let slot = app_cx.global::<AppRuntime>().launcher_slot();
        (slot.get(), slot.platform())
    });

    if let Some((handle, view)) = existing {
        cx.update(|app_cx| {
            let _ = handle.update(app_cx, |_, window, cx| {
                view.update(cx, |v, cx| v.on_hidden(window, cx));
            });
        });
    }

    if let Some(hwnd) = platform_handle {
        if let Err(err) = win_platform::set_window_visible(hwnd, false) {
            tracing::warn!(?err, "failed to hide launcher_win");
        }
        schedule_idle_teardown(
            "launcher_win",
            IDLE_TEARDOWN_DELAY,
            AppRuntime::launcher_slot_mut,
            |runtime| runtime.state().is_launcher_open(),
            cx,
        );
    } else {
        destroy_launcher_now(cx);
    }
}

/// Immediately clears transient assets and destroys `launcher_win` (on toggle-off or Quit).
pub(crate) fn destroy_launcher_now(cx: &mut AsyncApp) {
    let existing = cx.update(|app_cx| app_cx.global::<AppRuntime>().launcher_slot().get());
    if let Some((handle, view)) = existing {
        cx.update(|app_cx| {
            let _ = handle.update(app_cx, |_, window, cx| {
                view.update(cx, |v, cx| v.on_hidden(window, cx));
            });
        });
    }
    destroy_slot_now("launcher_win", AppRuntime::launcher_slot_mut, cx);
}

fn launcher_window_bounds(ui_scale: f32, cx: &App) -> Bounds<gpui_kit::Pixels> {
    let (origin_x, origin_y, area_width, area_height) = primary_visible_area(cx);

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
