use super::*;

fn sample_lines(count: usize, step_ms: u64) -> Vec<LyricLine> {
    (0..count)
        .map(|i| LyricLine::new((i as u64 + 1) * step_ms, format!("Lyric line {i}")))
        .collect()
}

#[test]
fn strips_title_artist_header_and_validates_lines_duration_and_coverage() {
    let query = TrackQuery::new("34+35", "Ariana Grande").with_duration_ms(173_710);
    let mut lines = vec![
        LyricLine::new(0, "34+35 (live from Vevo|Explicit) - Ariana Grande"),
        LyricLine::new(500, "Lyrics by: Ariana Grande"),
    ];
    lines.extend(sample_lines(4, 15_000));
    let mut too_short = SyncedLyrics::new(lines);
    assert!(matches!(
        sanitize_and_validate(&query, &mut too_short),
        Err(LyricRejectReason::TooFewLines { count: 4, min: 5 })
    ));

    let mut mismatch =
        SyncedLyrics::new(sample_lines(6, 20_000)).with_track_duration_ms(Some(120_000));
    assert!(matches!(
        sanitize_and_validate(&query, &mut mismatch),
        Err(LyricRejectReason::DurationMismatch { .. })
    ));

    let mut truncated = SyncedLyrics::new(sample_lines(6, 5_000));
    assert!(matches!(
        sanitize_and_validate(&query, &mut truncated),
        Err(LyricRejectReason::TruncatedTimeline { .. })
    ));

    let mut ok = SyncedLyrics::new(sample_lines(6, 20_000)).with_track_duration_ms(Some(174_000));
    assert!(sanitize_and_validate(&query, &mut ok).is_ok());
}

#[test]
fn detects_latin_dominant_queries() {
    assert!(is_latin_dominant_query(&TrackQuery::new(
        "34+35",
        "Ariana Grande"
    )));
    assert!(!is_latin_dominant_query(&TrackQuery::new(
        "Time (Feat. 라도)",
        "Trouble Maker"
    )));
    assert!(!is_latin_dominant_query(&TrackQuery::new("温柔", "五月天")));
    assert!(!is_latin_dominant_query(&TrackQuery::new("34+35", "")));
}

#[test]
fn detects_non_chinese_vs_chinese_lyrics() {
    let english = SyncedLyrics::new(vec![
        LyricLine::new(1_000, "Never gonna give you up"),
        LyricLine::new(2_000, "Never gonna let you down"),
    ]);
    assert!(is_likely_non_chinese_lyrics(&english));

    let japanese = SyncedLyrics::new(vec![
        LyricLine::new(1_000, "夢ならばどれほどよかったでしょう"),
        LyricLine::new(2_000, "未だにあなたのことを夢にみる"),
    ]);
    assert!(is_likely_non_chinese_lyrics(&japanese));

    let korean = SyncedLyrics::new(vec![
        LyricLine::new(1_000, "이 밤 그날의 반딧불을"),
        LyricLine::new(2_000, "당신의 창 가까이 보낼게요"),
    ]);
    assert!(is_likely_non_chinese_lyrics(&korean));

    let chinese = SyncedLyrics::new(vec![
        LyricLine::new(1_000, "天青色等烟雨 而我在等你"),
        LyricLine::new(2_000, "炊烟袅袅升起 隔江千万里"),
    ]);
    assert!(!is_likely_non_chinese_lyrics(&chinese));

    let chinese_with_en = SyncedLyrics::new(vec![
        LyricLine::new(1_000, "我的爱 Baby 不要说再见"),
        LyricLine::new(2_000, "星光下的我们一起走过"),
    ]);
    assert!(!is_likely_non_chinese_lyrics(&chinese_with_en));

    let empty = SyncedLyrics::new(vec![LyricLine::new(1_000, "...")]);
    assert!(!is_likely_non_chinese_lyrics(&empty));
}
