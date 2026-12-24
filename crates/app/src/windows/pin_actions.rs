use core_state::{AppCommand, EventBus, PinFeedbackKind};
use gpui_kit::AsyncApp;
use pin_window::{PinError, PinToggleOutcome};
use win_platform::PinWindowHandle;

const MAX_TITLE_CHARS: usize = 16;

/// Dispatches foreground window pinning/unpinning on the background executor and publishes notch feedback.
pub(crate) fn spawn_toggle_pin_active(
    handle: PinWindowHandle,
    event_bus: EventBus,
    cx: &mut AsyncApp,
) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = cx
            .background_executor()
            .spawn(async move { handle.toggle_foreground() })
            .await;
        let (kind, message) = format_toggle_feedback(result);
        if let Err(err) = event_bus.send_command(AppCommand::NotifyPinFeedback { kind, message }) {
            tracing::warn!(?err, "[pin-window] failed to dispatch toggle feedback");
        }
    })
    .detach();
}

/// Dispatches batch unpinning without emitting a notch toast (used when disabling `pin_window`).
pub(crate) fn spawn_unpin_all_silent(handle: PinWindowHandle, cx: &mut AsyncApp) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        if let Err(err) = cx
            .background_executor()
            .spawn(async move { handle.unpin_all() })
            .await
        {
            tracing::warn!(?err, "[pin-window] silent unpin_all failed");
        }
    })
    .detach();
}

/// Dispatches batch unpinning on the background executor and publishes notch feedback.
pub(crate) fn spawn_unpin_all(handle: PinWindowHandle, event_bus: EventBus, cx: &mut AsyncApp) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = cx
            .background_executor()
            .spawn(async move { handle.unpin_all() })
            .await;
        let (kind, message) = match result {
            Ok(0) => (PinFeedbackKind::Unpinned, "当前没有已置顶窗口".to_owned()),
            Ok(count) => (
                PinFeedbackKind::Unpinned,
                format!("已取消 {count} 个窗口置顶"),
            ),
            Err(err) => {
                tracing::warn!(?err, "[pin-window] unpin_all failed");
                (PinFeedbackKind::Error, "取消置顶失败".to_owned())
            }
        };
        if let Err(err) = event_bus.send_command(AppCommand::NotifyPinFeedback { kind, message }) {
            tracing::warn!(?err, "[pin-window] failed to dispatch unpin_all feedback");
        }
    })
    .detach();
}

fn format_toggle_feedback(result: Result<PinToggleOutcome, PinError>) -> (PinFeedbackKind, String) {
    match result {
        Ok(PinToggleOutcome::Pinned(info)) => {
            let short = truncate_title(&info.title, MAX_TITLE_CHARS);
            (PinFeedbackKind::Pinned, format!("已置顶 · {short}"))
        }
        Ok(PinToggleOutcome::Unpinned { title, .. }) => {
            let short = truncate_title(&title, MAX_TITLE_CHARS);
            (PinFeedbackKind::Unpinned, format!("已取消置顶 · {short}"))
        }
        Err(PinError::AccessDenied) => {
            tracing::warn!("[pin-window] cannot pin elevated window (AccessDenied)");
            (
                PinFeedbackKind::AccessDenied,
                "管理员窗口无法置顶".to_owned(),
            )
        }
        Err(PinError::ForbiddenWindow) => {
            (PinFeedbackKind::Error, "无法置顶系统或自身窗口".to_owned())
        }
        Err(PinError::WindowNotVisible | PinError::NoActiveWindow) => {
            (PinFeedbackKind::Error, "当前没有可置顶窗口".to_owned())
        }
        Err(err) => {
            tracing::warn!(?err, "[pin-window] toggle_foreground failed");
            (PinFeedbackKind::Error, "窗口置顶操作失败".to_owned())
        }
    }
}

fn truncate_title(title: &str, max_chars: usize) -> String {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return "窗口".to_owned();
    }
    let mut chars = trimmed.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

#[cfg(test)]
#[path = "../../../../tests/app/windows/pin_actions_tests.rs"]
mod tests;
