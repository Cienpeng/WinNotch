use super::*;

#[test]
fn hidpi_top_center_and_hotzone_scale_correctly() {
    let m_150 = MonitorInfo::new(
        PhysicalRect::new(0, 0, 3840, 2160),
        PhysicalRect::new(0, 0, 3840, 2088),
        1.5,
        true,
    );
    let notch = m_150.top_center_rect(220.0, 38.0);
    assert_eq!(notch, PhysicalRect::new(1755, 0, 330, 57));

    let hotzone = m_150.top_edge_hotzone(5.0);
    assert_eq!(hotzone, PhysicalRect::new(0, 0, 3840, 8));

    let m_125 = MonitorInfo::new(
        PhysicalRect::new(1920, 0, 2560, 1440),
        PhysicalRect::new(1920, 0, 2560, 1380),
        1.25,
        false,
    );
    let secondary_notch = m_125.top_center_rect(640.0, 160.0);
    assert_eq!(secondary_notch, PhysicalRect::new(2800, 0, 800, 200));

    let explicit_scale = m_150.top_center_rect_with_scale(168.0, 30.0, 1.5);
    assert_eq!(explicit_scale, PhysicalRect::new(1794, 0, 252, 45));

    let fallback_scale = m_150.top_center_rect_with_scale(168.0, 30.0, 0.0);
    assert_eq!(fallback_scale, PhysicalRect::new(1794, 0, 252, 45));

    let sidebar_dock = m_150.right_dock_rect(360.0, 0.85);
    assert_eq!(sidebar_dock, PhysicalRect::new(3300, 156, 540, 1775));

    let launcher_dock = m_150.launcher_center_rect(680.0, 460.0, 0.20);
    assert_eq!(launcher_dock, PhysicalRect::new(1410, 418, 1020, 690));
}

#[test]
fn tray_menu_popup_positions_above_taskbar_and_flips_submenu_near_left_edge() {
    let monitor = MonitorInfo::new(
        PhysicalRect::new(0, 0, 1920, 1080),
        PhysicalRect::new(0, 0, 1920, 1040),
        1.0,
        true,
    );
    let layout = TrayMenuLayout::new(228.0, 300.0, 180.0, 6.0, 20.0, 18.0, 24.0);

    // Bottom-right taskbar click: submenu opens to the left, main card stays inside work area.
    let (rect_br, placement_br) = monitor.tray_menu_popup_rect(1850, 1060, layout);
    assert!(!placement_br.submenu_on_right());
    let main_card_x = rect_br.x + 20 + 186;
    let main_card_y = rect_br.y + 18;
    assert_eq!(main_card_x + 228, 1920 - 8);
    assert_eq!(main_card_y + 300, 1040 - 8);

    // Bottom-left click: not enough room on left for submenu, so submenu flips right.
    let (rect_bl, placement_bl) = monitor.tray_menu_popup_rect(40, 1060, layout);
    assert!(placement_bl.submenu_on_right());
    let main_card_x_bl = rect_bl.x + 20;
    assert_eq!(main_card_x_bl, 8);
}
