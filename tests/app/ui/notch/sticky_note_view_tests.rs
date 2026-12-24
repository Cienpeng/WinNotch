use super::*;

#[test]
fn sticky_marquee_loops_leftward_with_start_pause() {
    assert_eq!(compute_sticky_marquee_offset(0.0, 5.0, 1.0), 0.0);
    assert_eq!(compute_sticky_marquee_offset(0.8, 5.0, 1.0), 0.0);

    // cycle_w = 160 px (e.g. 120 text + 40 gap), speed = 32 px/s => travel = 5.0s
    // pause = 1.35s => full cycle = 6.35s
    assert_eq!(compute_sticky_marquee_offset(160.0, 0.0, 1.0), 0.0);
    assert_eq!(compute_sticky_marquee_offset(160.0, 1.2, 1.0), 0.0);
    assert_eq!(compute_sticky_marquee_offset(160.0, 1.34, 1.0), 0.0);

    let mid = compute_sticky_marquee_offset(160.0, 1.35 + 2.5, 1.0);
    assert!((mid - 80.0).abs() < 0.01);

    let near_end = compute_sticky_marquee_offset(160.0, 1.35 + 4.9, 1.0);
    assert!((near_end - 156.8).abs() < 0.05);
    assert!(near_end > mid);

    // Wrapping past cycle_secs returns to 0.0 and holds start pause again.
    let cycle_secs = START_PAUSE_SECS + 160.0 / SCROLL_SPEED_PX_S;
    assert_eq!(compute_sticky_marquee_offset(160.0, cycle_secs, 1.0), 0.0);
    assert_eq!(
        compute_sticky_marquee_offset(160.0, cycle_secs + 1.0, 1.0),
        0.0
    );
    let second_cycle_mid =
        compute_sticky_marquee_offset(160.0, cycle_secs + START_PAUSE_SECS + 2.5, 1.0);
    assert!((second_cycle_mid - 80.0).abs() < 0.01);

    // Scaled speed scales proportionally (1.25x => 40 px/s, 2.0s travel => 80 px).
    let scaled_mid = compute_sticky_marquee_offset(200.0, START_PAUSE_SECS + 2.0, 1.25);
    assert!((scaled_mid - 80.0).abs() < 0.05);

    // Verify strictly non-decreasing leftward scroll throughout travel phase.
    let mut prev = 0.0;
    let mut step = 0;
    while step < 50 {
        let t = START_PAUSE_SECS + step as f32 * 0.1;
        let cur = compute_sticky_marquee_offset(160.0, t, 1.0);
        assert!(cur >= prev, "offset decreased: {prev} -> {cur} at t={t}");
        assert!(cur < 160.0);
        prev = cur;
        step += 1;
    }
}
