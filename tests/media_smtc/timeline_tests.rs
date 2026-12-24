use std::time::Duration;

use super::*;

#[test]
fn playing_extrapolates_with_rate_and_clamps_to_duration() {
    let anchor = Instant::now();
    let timeline = MediaTimeline::new(10_000, 30_000, 1.5, PlaybackStatus::Playing, anchor);

    assert_eq!(timeline.estimated_position_ms(anchor), 10_000);
    assert_eq!(
        timeline.estimated_position_ms(anchor + Duration::from_millis(4_000)),
        16_000
    );
    assert_eq!(
        timeline.estimated_position_ms(anchor + Duration::from_secs(60)),
        30_000
    );
    assert!((timeline.progress_ratio(anchor + Duration::from_secs(60)) - 1.0).abs() < f32::EPSILON);
}

#[test]
fn paused_and_stopped_freeze_position_and_zero_duration_extrapolates() {
    let anchor = Instant::now();
    let paused = MediaTimeline::new(12_345, 60_000, 1.0, PlaybackStatus::Paused, anchor);
    assert_eq!(
        paused.estimated_position_ms(anchor + Duration::from_secs(20)),
        12_345
    );

    let stopped = MediaTimeline::new(12_345, 60_000, 1.0, PlaybackStatus::Stopped, anchor);
    assert_eq!(
        stopped.estimated_position_ms(anchor + Duration::from_secs(20)),
        12_345
    );

    let zero_dur_playing = MediaTimeline::new(0, 0, 1.0, PlaybackStatus::Playing, anchor);
    assert_eq!(zero_dur_playing.baseline_position_ms(), 0);
    assert_eq!(
        zero_dur_playing.estimated_position_ms(anchor + Duration::from_secs(5)),
        5_000
    );
    assert_eq!(zero_dur_playing.progress_ratio(anchor), 0.0);

    let zero_dur_paused = MediaTimeline::new(5_000, 0, 1.0, PlaybackStatus::Paused, anchor);
    assert_eq!(
        zero_dur_paused.estimated_position_ms(anchor + Duration::from_secs(10)),
        5_000
    );
}

#[test]
fn sanitizes_playback_rate_and_adjusts_filetime_only_when_playing() {
    assert_eq!(ticks_100ns_to_ms(123_450_000), 12_345);
    assert_eq!(sanitize_playback_rate(0.0), 1.0);
    assert_eq!(sanitize_playback_rate(-2.0), 1.0);
    assert_eq!(sanitize_playback_rate(f64::NAN), 1.0);
    assert_eq!(sanitize_playback_rate(8.0), 4.0);
    assert_eq!(sanitize_playback_rate(0.1), 0.25);

    let base_ft: i64 = 133_000_000_000_000_000;
    let later_ft = base_ft + 2_500 * TICKS_PER_MS;

    assert_eq!(
        adjust_baseline_for_filetime(
            10_000,
            120_000,
            1.0,
            PlaybackStatus::Playing,
            base_ft,
            later_ft
        ),
        12_500
    );
    assert_eq!(
        adjust_baseline_for_filetime(5_000, 0, 1.0, PlaybackStatus::Playing, 0, later_ft),
        5_000
    );
    assert_eq!(
        adjust_baseline_for_filetime(
            10_000,
            120_000,
            1.0,
            PlaybackStatus::Paused,
            base_ft,
            later_ft
        ),
        10_000
    );
    assert_eq!(
        adjust_baseline_for_filetime(
            10_000,
            11_000,
            1.0,
            PlaybackStatus::Playing,
            base_ft,
            later_ft
        ),
        11_000
    );
    assert!(current_windows_filetime_100ns().is_some());
}
