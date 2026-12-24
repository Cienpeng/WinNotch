use super::*;

#[test]
fn direct_composition_window_toggles_transparent_while_keeping_layered() {
    let base = EX_STYLE_NOREDIRECTIONBITMAP | 0x0800_0088;
    let enabled = compute_click_through_ex_style(base, true);
    assert_ne!(enabled & EX_STYLE_LAYERED, 0);
    assert_ne!(enabled & EX_STYLE_TRANSPARENT, 0);
    assert_ne!(enabled & EX_STYLE_NOREDIRECTIONBITMAP, 0);
    assert!(!needs_layered_alpha_init(base, true));

    let disabled = compute_click_through_ex_style(enabled, false);
    assert_ne!(disabled & EX_STYLE_LAYERED, 0);
    assert_eq!(disabled & EX_STYLE_TRANSPARENT, 0);
    assert_ne!(disabled & EX_STYLE_NOREDIRECTIONBITMAP, 0);
}

#[test]
fn fallback_window_initializes_layered_alpha_only_on_first_enable() {
    let base = 0x0800_0088_u32;
    assert!(needs_layered_alpha_init(base, true));

    let enabled = compute_click_through_ex_style(base, true);
    assert_ne!(enabled & EX_STYLE_LAYERED, 0);
    assert_ne!(enabled & EX_STYLE_TRANSPARENT, 0);

    let disabled = compute_click_through_ex_style(enabled, false);
    assert_ne!(disabled & EX_STYLE_LAYERED, 0);
    assert_eq!(disabled & EX_STYLE_TRANSPARENT, 0);
    assert!(!needs_layered_alpha_init(disabled, true));
}

#[test]
fn centered_top_drag_hotzone_uses_8px_height_and_centers_horizontally() {
    let monitor = PhysicalRect::new(0, 0, 2560, 1440);
    assert_eq!(
        centered_top_drag_hotzone(monitor, 400),
        PhysicalRect::new(1080, 0, 400, 8)
    );
    assert_eq!(
        centered_top_drag_hotzone(monitor, 4000),
        PhysicalRect::new(0, 0, 2560, 8)
    );
}
