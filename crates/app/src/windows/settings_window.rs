use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, BorrowAppContext as _, Entity, Result, Task,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
};

use crate::state::AppRuntime;
use crate::theme::{SETTINGS_HEIGHT, SETTINGS_WIDTH};
use crate::ui::settings::SettingsWindow;
use crate::windows::common::{
    centered_window_bounds, open_or_focus_normal_window, open_window_with_view,
    register_window_platform_handle,
};

/// Opens the single-instance centered `settings_win` on demand, or focuses it if already open.
pub(crate) async fn open_or_focus_settings(cx: &mut AsyncApp) {
    let (ui_scale, dark_mode) = cx.update(|app_cx| {
        let cfg = app_cx.global::<AppRuntime>().state().config();
        (cfg.ui_scale_factor(), cfg.dark_mode())
    });

    open_or_focus_normal_window(
        "settings_win",
        AppRuntime::settings_slot,
        AppRuntime::settings_slot_mut,
        |runtime| {
            runtime.take_settings_window();
        },
        (SETTINGS_WIDTH * ui_scale, SETTINGS_HEIGHT * ui_scale),
        dark_mode,
        |_, _, _| {},
        SettingsWindow::focus_handle,
        move |app_cx| open_settings_window(ui_scale, app_cx),
        cx,
    )
    .await;
}

/// Commits any uncommitted numeric inputs in an open `settings_win` (e.g. right before Quit).
pub(crate) fn commit_pending_settings_inputs(cx: &mut AsyncApp) {
    cx.update(|app_cx| {
        let existing = app_cx.global::<AppRuntime>().settings_window();
        if let Some((handle, view)) = existing {
            let _ = handle.update(app_cx, |_, window, cx| {
                view.update(cx, |v, cx| v.commit_pending_inputs(window, cx));
            });
        }
    });
}

/// Closes and destroys `settings_win`, committing pending edits and releasing its handle.
pub(crate) fn close_settings(cx: &mut AsyncApp) {
    commit_pending_settings_inputs(cx);
    cx.update(|app_cx| {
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
    let bounds = centered_window_bounds(
        SETTINGS_WIDTH * ui_scale,
        SETTINGS_HEIGHT * ui_scale,
        480.0,
        360.0,
        cx,
    );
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

    open_window_with_view(options, "settings_win", cx, move |window, cx| {
        register_window_platform_handle(
            window,
            "settings_win",
            true,
            |runtime, hwnd| runtime.settings_slot_mut().set_platform(hwnd),
            cx,
        );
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
        let root = cx.new(|cx| gpui_kit::component::Root::new(view.clone(), window, cx));
        (view, root)
    })
}
