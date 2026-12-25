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

#[test]
fn popup_dismiss_tracker_closes_on_outside_click_even_without_foreground() {
    let mut tracker = PopupDismissTracker::new();
    // Initial sample while opening click is still held: never dismisses prematurely.
    assert!(!tracker.should_dismiss(PopupDismissSnapshot::new(false, true, false), false));
    // Release of opening click.
    assert!(!tracker.should_dismiss(PopupDismissSnapshot::new(false, false, false), false));
    // Clicking inside the popup stays open.
    assert!(!tracker.should_dismiss(PopupDismissSnapshot::new(false, true, true), true));
    assert!(!tracker.should_dismiss(PopupDismissSnapshot::new(false, false, true), true));
    // Clicking anywhere outside dismisses immediately even when foreground was never acquired.
    assert!(tracker.should_dismiss(PopupDismissSnapshot::new(false, true, false), true));
}

#[test]
fn popup_dismiss_tracker_closes_on_foreground_loss_after_settle() {
    let mut tracker = PopupDismissTracker::new();
    assert!(!tracker.should_dismiss(PopupDismissSnapshot::new(true, false, false), false));
    // Brief foreground flicker during initial settle does not prematurely close.
    assert!(!tracker.should_dismiss(PopupDismissSnapshot::new(false, false, false), false));
    // After settle, acquiring foreground then losing it (e.g. Alt+Tab) closes immediately.
    assert!(!tracker.should_dismiss(PopupDismissSnapshot::new(true, false, false), true));
    assert!(tracker.should_dismiss(PopupDismissSnapshot::new(false, false, false), true));
}
