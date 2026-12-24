use super::*;

#[test]
fn launcher_shadow_margins_prevent_gaussian_tail_clipping() {
    let min_clearance = 3.0 * LAUNCHER_SHADOW_BLUR;
    assert!(LAUNCHER_SHADOW_PAD_X >= min_clearance);
    assert!(LAUNCHER_SHADOW_PAD_TOP + LAUNCHER_SHADOW_OFFSET_Y >= min_clearance);
    assert!(LAUNCHER_SHADOW_PAD_BOTTOM - LAUNCHER_SHADOW_OFFSET_Y >= min_clearance);
    assert_eq!(
        LAUNCHER_WIDTH,
        LAUNCHER_CARD_WIDTH + LAUNCHER_SHADOW_PAD_X * 2.0
    );
    assert_eq!(
        LAUNCHER_COMPACT_HEIGHT,
        LAUNCHER_SHADOW_PAD_TOP + LAUNCHER_CAPSULE_HEIGHT + LAUNCHER_SHADOW_PAD_BOTTOM
    );
    assert_eq!(
        LAUNCHER_HEIGHT,
        LAUNCHER_SHADOW_PAD_TOP
            + LAUNCHER_CAPSULE_HEIGHT
            + LAUNCHER_CARD_GAP
            + LAUNCHER_RESULTS_CARD_HEIGHT
            + LAUNCHER_SHADOW_PAD_BOTTOM
    );
}
