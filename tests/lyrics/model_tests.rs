use super::*;

#[test]
fn lyric_models_and_timeline_lookup_work() {
    let lyrics = SyncedLyrics::new(vec![
        LyricLine::new(1_000, "Line 1").with_translation("第一行"),
        LyricLine::new(4_500, "Line 2"),
    ])
    .with_source("qqmusic")
    .with_track_duration_ms(Some(180_000));

    assert!(lyrics.active_line_at(500).is_none());
    assert_eq!(lyrics.active_line_index_at(1_000).map(|(i, _)| i), Some(0));
    assert_eq!(
        lyrics.active_line_at(1_000).map(|l| l.original.as_str()),
        Some("Line 1")
    );
    assert_eq!(
        lyrics.active_line_at(4_499).map(|l| l.original.as_str()),
        Some("Line 1")
    );
    assert_eq!(
        lyrics.active_line_at(4_500).map(|l| l.original.as_str()),
        Some("Line 2")
    );
    assert!(lyrics.has_translation());
    assert!(lyrics.duration_matches(Some(183_000), 5_000));
    assert!(!lyrics.duration_matches(Some(190_000), 5_000));

    let query = TrackQuery::new(" 밤편지 ", "  IU ")
        .with_album("Palette")
        .with_duration_ms(253_100);
    assert_eq!(query.normalized_title(), "밤편지");
    assert_eq!(query.normalized_artist(), "iu");
    assert_eq!(query.duration_bucket(), 127);
    assert_eq!(query.cache_key(), "밤편지::iu::127");
}
