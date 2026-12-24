use super::*;

#[test]
fn bar_heights_stay_within_expected_bounds() {
    let paused = bar_heights(12.34, false);
    assert_eq!(paused, PAUSED_HEIGHTS);
    for h in paused {
        assert!((MIN_BAR_HEIGHT..=MAX_BAR_HEIGHT).contains(&h));
    }

    for step in 0..60 {
        let phase = step as f32 * 0.17;
        let playing = bar_heights(phase, true);
        for h in playing {
            assert!((MIN_BAR_HEIGHT..=MAX_BAR_HEIGHT).contains(&h));
        }
    }
}
