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
