use super::*;

#[test]
fn shell_class_and_fullscreen_rect_helpers_work() {
    let progman: Vec<u16> = "Progman".encode_utf16().collect();
    let tray: Vec<u16> = "Shell_TrayWnd".encode_utf16().collect();
    let staging: Vec<u16> = "ForegroundStaging".encode_utf16().collect();
    let chrome: Vec<u16> = "Chrome_WidgetWin_1".encode_utf16().collect();
    assert!(is_shell_class_utf16(&progman));
    assert!(is_shell_class_utf16(&tray));
    assert!(is_shell_class_utf16(&staging));
    assert!(!is_shell_class_utf16(&chrome));

    assert!(rect_covers_monitor((0, 0, 2560, 1440), (0, 0, 2560, 1440)));
    assert!(!rect_covers_monitor((0, 0, 2560, 1380), (0, 0, 2560, 1440)));
}

#[test]
fn overlay_ex_style_and_quns_busy_rules_prevent_false_fullscreen() {
    const TOOLWINDOW: u32 = 0x0000_0080;
    const NOACTIVATE: u32 = 0x0800_0000;
    assert!(is_non_app_overlay_ex_style_bits(
        0x0808_0080,
        TOOLWINDOW,
        NOACTIVATE
    ));
    assert!(is_non_app_overlay_ex_style_bits(
        TOOLWINDOW, TOOLWINDOW, NOACTIVATE
    ));
    assert!(is_non_app_overlay_ex_style_bits(
        NOACTIVATE, TOOLWINDOW, NOACTIVATE
    ));
    assert!(!is_non_app_overlay_ex_style_bits(
        0x0000_0100,
        TOOLWINDOW,
        NOACTIVATE
    ));

    assert!(!resolve_quns_fullscreen(QunsKind::Busy, false));
    assert!(resolve_quns_fullscreen(QunsKind::Busy, true));
    assert!(resolve_quns_fullscreen(
        QunsKind::ExclusiveOrPresentation,
        false
    ));
    assert!(!resolve_quns_fullscreen(QunsKind::Other, true));
}
