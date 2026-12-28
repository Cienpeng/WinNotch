use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use anyhow::anyhow;
use gpui_kit::{
    AnyWindowHandle, App, AsyncApp, BorrowAppContext as _, Bounds, Entity, FocusHandle, Render,
    Result, Task, Window, WindowOptions, point, size,
};
use win_platform::PlatformWindowHandle;

use crate::state::{AppRuntime, WindowSlot};
use crate::theme::window_px;

pub(crate) const FALLBACK_DISPLAY_WIDTH: f32 = 1280.0;
pub(crate) const FALLBACK_DISPLAY_HEIGHT: f32 = 800.0;

/// Delay before destroying hidden `sidebar_win` and `launcher_win` to reclaim D3D11 RAM/VRAM.
pub(crate) const IDLE_TEARDOWN_DELAY: Duration = Duration::from_secs(20);
/// Delay before destroying hidden `tray_menu_win` to reclaim D3D11 RAM/VRAM.
pub(crate) const TRAY_MENU_IDLE_TEARDOWN_DELAY: Duration = Duration::from_secs(15);

/// Returns `(origin_x, origin_y, width, height)` of the primary display's visible work area.
pub(crate) fn primary_visible_area(cx: &App) -> (f32, f32, f32, f32) {
    cx.primary_display()
        .map(|display| {
            let bounds = display.visible_bounds();
            (
                bounds.origin.x.as_f32(),
                bounds.origin.y.as_f32(),
                bounds.size.width.as_f32(),
                bounds.size.height.as_f32(),
            )
        })
        .unwrap_or((0.0, 0.0, FALLBACK_DISPLAY_WIDTH, FALLBACK_DISPLAY_HEIGHT))
}

/// Computes centered window bounds on the primary display clamped to `[min_w..=area_w, min_h..=area_h]`.
pub(crate) fn centered_window_bounds(
    target_w: f32,
    target_h: f32,
    min_w: f32,
    min_h: f32,
    cx: &App,
) -> Bounds<gpui_kit::Pixels> {
    let (origin_x, origin_y, area_width, area_height) = primary_visible_area(cx);
    let width = target_w.min(area_width).max(min_w);
    let height = target_h.min(area_height).max(min_h);
    let x = origin_x + ((area_width - width) * 0.5).max(0.0);
    let y = origin_y + ((area_height - height) * 0.5).max(0.0);
    Bounds::new(
        point(window_px(x), window_px(y)),
        size(window_px(width), window_px(height)),
    )
}

/// Opens a GPUI window whose root wraps an inner `Entity<V>`, returning `(AnyWindowHandle, Entity<V>)`.
pub(crate) fn open_window_with_view<V, R, F>(
    options: WindowOptions,
    label: &'static str,
    cx: &mut App,
    build: F,
) -> Task<Result<(AnyWindowHandle, Entity<V>)>>
where
    V: 'static,
    R: Render + 'static,
    F: FnOnce(&mut Window, &mut App) -> (Entity<V>, Entity<R>) + 'static,
{
    let built: Rc<RefCell<Option<Entity<V>>>> = Rc::new(RefCell::new(None));
    let window = cx.open_window(options, {
        let built = built.clone();
        move |window, cx| {
            let (view, root) = build(window, cx);
            *built.borrow_mut() = Some(view);
            root
        }
    });

    cx.spawn(async move |_| {
        let window = window.await?;
        let view = built
            .borrow_mut()
            .take()
            .ok_or_else(|| anyhow!("{label} failed to construct view entity"))?;
        Ok((window.into(), view))
    })
}

/// Extracts a Win32 HWND from `window`, optionally sets the embedded app icon, and stores it.
pub(crate) fn register_window_platform_handle(
    window: &Window,
    label: &'static str,
    apply_icon: bool,
    store: impl FnOnce(&mut AppRuntime, PlatformWindowHandle),
    cx: &mut App,
) {
    match win_platform::handle_from_window(window) {
        Ok(hwnd) => {
            if apply_icon && let Err(err) = win_platform::apply_app_icon_to_hwnd(hwnd) {
                tracing::warn!(?err, window = label, "failed to apply embedded app icon");
            }
            cx.update_global::<AppRuntime, _>(|runtime, _| store(runtime, hwnd));
        }
        Err(err) => tracing::warn!(?err, window = label, "failed to extract platform handle"),
    }
}

/// Schedules delayed destruction (`window.remove_window()`) for a hidden secondary window slot.
///
/// Re-showing the window calls [`WindowSlot::cancel_teardown`], dropping this timer cleanly.
pub(crate) fn schedule_idle_teardown<V: 'static>(
    label: &'static str,
    delay: Duration,
    slot_mut: fn(&mut AppRuntime) -> &mut WindowSlot<V>,
    is_visible: fn(&AppRuntime) -> bool,
    cx: &mut AsyncApp,
) {
    let gen_opt = cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            if runtime.is_quitting() || is_visible(runtime) {
                return None;
            }
            slot_mut(runtime).begin_teardown()
        })
    });
    let Some(generation) = gen_opt else {
        return;
    };

    let task = cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(delay).await;
        cx.update(|app_cx| {
            let handle = app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                if is_visible(runtime) {
                    return None;
                }
                slot_mut(runtime).take_if_teardown_gen(generation)
            });
            if let Some(handle) = handle {
                match handle.update(app_cx, |_, window, _| window.remove_window()) {
                    Ok(()) => {
                        tracing::info!(
                            window = label,
                            "destroyed idle hidden window to reclaim RAM/VRAM"
                        );
                    }
                    Err(err) => {
                        tracing::debug!(
                            ?err,
                            window = label,
                            "idle hidden window was already closed before teardown"
                        );
                    }
                }
            }
        });
    });

    cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            slot_mut(runtime).set_teardown_task(generation, task);
        });
    });
}

/// Immediately clears `slot_mut` and destroys its GPUI window if present.
pub(crate) fn destroy_slot_now<V: 'static>(
    label: &'static str,
    slot_mut: fn(&mut AppRuntime) -> &mut WindowSlot<V>,
    cx: &mut AsyncApp,
) {
    cx.update(|app_cx| {
        let handle = app_cx.update_global::<AppRuntime, _>(|runtime, _| slot_mut(runtime).take());
        if let Some(handle) = handle
            && let Err(err) = handle.update(app_cx, |_, window, _| window.remove_window())
        {
            tracing::debug!(?err, window = label, "failed to destroy window slot");
        }
    });
}

/// Opens a single-instance standard window (`settings_win`, `clipboard_detail_win`), or updates
/// and focuses the existing instance when already open (recovering automatically if dead).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn open_or_focus_normal_window<V: 'static>(
    label: &'static str,
    slot: fn(&AppRuntime) -> &WindowSlot<V>,
    slot_mut: fn(&mut AppRuntime) -> &mut WindowSlot<V>,
    on_take_dead: fn(&mut AppRuntime),
    target_size: (f32, f32),
    dark_mode: bool,
    on_existing: impl FnOnce(&Entity<V>, &mut Window, &mut App),
    focus_handle_of: fn(&V) -> FocusHandle,
    open_fn: impl FnOnce(&mut App) -> Task<Result<(AnyWindowHandle, Entity<V>)>>,
    cx: &mut AsyncApp,
) {
    let (existing, platform_handle) = cx.update(|app_cx| {
        let s = slot(app_cx.global::<AppRuntime>());
        (s.get(), s.platform())
    });

    if let Some((handle, view)) = existing {
        let mut on_existing = Some(on_existing);
        let alive = cx.update(|app_cx| {
            handle
                .update(app_cx, |_, window, cx| {
                    if let Some(f) = on_existing.take() {
                        f(&view, window, cx);
                    }
                    window.activate_window();
                    focus_handle_of(view.read(cx)).focus(window, cx);
                })
                .is_ok()
        });
        if alive {
            if let Some(hwnd) = platform_handle
                && let Err(err) = win_platform::focus_normal_window(hwnd)
            {
                tracing::warn!(?err, window = label, "failed to focus existing window");
            }
            return;
        }
        cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| on_take_dead(runtime));
        });
    }

    let open_task = cx.update(open_fn);
    match open_task.await {
        Ok((handle, view)) => {
            let hwnd = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    let s = slot_mut(runtime);
                    s.set(handle, view.clone());
                    s.platform()
                })
            });
            if let Some(hwnd) = hwnd {
                if let Err(err) = win_platform::configure_settings_window(hwnd, dark_mode) {
                    tracing::warn!(?err, window = label, "failed to configure DWM styling");
                }
                if let Err(err) =
                    win_platform::center_window_on_primary(hwnd, target_size.0, target_size.1)
                {
                    tracing::warn!(?err, window = label, "failed to center on primary monitor");
                }
                if let Err(err) = win_platform::focus_normal_window(hwnd) {
                    tracing::warn!(?err, window = label, "failed to focus newly opened window");
                }
            }
            cx.update(|app_cx| {
                let _ = handle.update(app_cx, |_, window, cx| {
                    window.activate_window();
                    focus_handle_of(view.read(cx)).focus(window, cx);
                    window.bounds_changed(cx);
                });
            });
        }
        Err(err) => tracing::error!(?err, window = label, "failed to open window"),
    }
}
