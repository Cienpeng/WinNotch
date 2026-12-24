use super::*;

#[test]
fn truncate_title_handles_unicode_and_empty() {
    assert_eq!(truncate_title("   ", 8), "窗口");
    assert_eq!(truncate_title("记事本", 8), "记事本");
    assert_eq!(
        truncate_title("这是一个非常长的中文窗口标题示例", 6),
        "这是一个非常…"
    );
}

#[test]
fn formats_access_denied_and_toggle_messages() {
    assert_eq!(
        format_toggle_feedback(Err(PinError::AccessDenied)),
        (
            PinFeedbackKind::AccessDenied,
            "管理员窗口无法置顶".to_owned()
        )
    );
    assert_eq!(
        format_toggle_feedback(Ok(PinToggleOutcome::Unpinned {
            hwnd: 1,
            title: "Notes".to_owned(),
        })),
        (PinFeedbackKind::Unpinned, "已取消置顶 · Notes".to_owned())
    );
}
