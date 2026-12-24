use super::*;

#[test]
fn marquee_holds_lead_scrolls_independently_and_stops_at_tail() {
    let mk = |o, t| MarqueeFrame {
        box_w: 260.0,
        original: o,
        translation: t,
    };
    let short = compute_marquee_layout(180.0, 260.0, Some(4_000), 1.5, 1.0, true);
    let lead = compute_marquee_layout(360.0, 260.0, Some(3_400), 0.5, 1.0, true);
    let mid = compute_marquee_layout(360.0, 260.0, Some(3_400), 1.8, 1.0, true);
    let tail = compute_marquee_layout(360.0, 260.0, Some(3_400), 4.0, 1.0, true);

    assert!(!short.needs_scroll && short.offset_x == 0.0 && !short.is_animating);
    assert!(lead.needs_scroll && lead.offset_x == 0.0 && lead.is_animating);
    assert!(mid.is_animating && (mid.offset_x - 50.0).abs() < 0.01);
    assert!(!compute_marquee_layout(360.0, 260.0, Some(3_400), 1.8, 1.0, false).is_animating);
    assert!(mk(mid, short).needs_animation() && mk(short, mid).needs_animation());
    assert!((tail.offset_x - 100.0).abs() < 0.01 && !tail.is_animating);
    assert!(!mk(tail, short).needs_animation());
}
