use super::*;

#[test]
fn forbidden_class_blacklist_blocks_shell_and_overlay() {
    assert!(is_forbidden_class_name("Progman"));
    assert!(is_forbidden_class_name("WorkerW"));
    assert!(is_forbidden_class_name("Shell_TrayWnd"));
    assert!(is_forbidden_class_name("Shell_SecondaryTrayWnd"));
    assert!(is_forbidden_class_name("Windows.UI.Core.CoreWindow"));
    assert!(is_forbidden_class_name("WinNotchPinBorderOverlay"));
    assert!(!is_forbidden_class_name("Notepad"));
    assert!(!is_forbidden_class_name("Chrome_WidgetWin_1"));
}

#[test]
fn clamp_rect_to_bounds_prevents_cross_monitor_bleed() {
    let maximized = PhysicalRect::new(-8, -8, 1936, 1056);
    let work_area = PhysicalRect::new(0, 0, 1920, 1032);
    assert_eq!(
        clamp_rect_to_bounds(maximized, work_area),
        PhysicalRect::new(0, 0, 1920, 1032)
    );
}
