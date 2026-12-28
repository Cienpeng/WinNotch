use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, BorrowAppContext as _, Entity, Result, Task,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
};

use crate::state::AppRuntime;
use crate::ui::clipboard_detail_window::{
    CLIPBOARD_DETAIL_HEIGHT, CLIPBOARD_DETAIL_WIDTH, ClipboardDetailWindow,
};
use crate::windows::common::{
    centered_window_bounds, destroy_slot_now, open_or_focus_normal_window, open_window_with_view,
    register_window_platform_handle,
};

/// Opens the single-instance centered `clipboard_detail_win`, or updates its text and focuses it.
pub(crate) async fn open_or_update_clipboard_detail(text: String, cx: &mut AsyncApp) {
    let dark_mode = cx.update(|app_cx| app_cx.global::<AppRuntime>().state().config().dark_mode());
    let update_text = text.clone();

    open_or_focus_normal_window(
        "clipboard_detail_win",
        AppRuntime::clipboard_detail_slot,
        AppRuntime::clipboard_detail_slot_mut,
        |runtime| {
            runtime.take_clipboard_detail_window();
        },
        (CLIPBOARD_DETAIL_WIDTH, CLIPBOARD_DETAIL_HEIGHT),
        dark_mode,
        move |view, _, cx| {
            view.update(cx, |v, cx| v.set_text(update_text, cx));
        },
        ClipboardDetailWindow::focus_handle,
        move |app_cx| open_detail_window(text, app_cx),
        cx,
    )
    .await;
}

/// Closes and destroys the single-instance clipboard detail preview window if open.
pub(crate) fn close_clipboard_detail(cx: &mut AsyncApp) {
    destroy_slot_now(
        "clipboard_detail_win",
        AppRuntime::clipboard_detail_slot_mut,
        cx,
    );
}

fn open_detail_window(
    text: String,
    cx: &mut App,
) -> Task<Result<(AnyWindowHandle, Entity<ClipboardDetailWindow>)>> {
    let bounds = centered_window_bounds(
        CLIPBOARD_DETAIL_WIDTH,
        CLIPBOARD_DETAIL_HEIGHT,
        360.0,
        280.0,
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
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Opaque,
        ..Default::default()
    };

    open_window_with_view(options, "clipboard_detail_win", cx, move |window, cx| {
        register_window_platform_handle(
            window,
            "clipboard_detail_win",
            true,
            |runtime, hwnd| runtime.clipboard_detail_slot_mut().set_platform(hwnd),
            cx,
        );
        window.set_window_title("文本详情 - WinNotch");
        let view = cx.new(|cx| ClipboardDetailWindow::new(text, cx));
        window.on_window_should_close(cx, move |_, cx| {
            cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.take_clipboard_detail_window();
            });
            true
        });
        let root = cx.new(|cx| gpui_kit::component::Root::new(view.clone(), window, cx));
        (view, root)
    })
}
