use super::*;

#[test]
fn parses_lrc_metadata_and_merges_bilingual_within_tolerance() {
    let orig = "[ti:Through the Night]\n[ar:IU]\n[00:01.00]作词：IU\n[00:02.00]Lyrics by: Someone\n[00:03.00]Composed by Artist\n[00:10.50]이 밤 그날의 &apos;반딧불&apos;을\n[00:15.200][00:45.00]사랑한다는 말이에요\n";
    let trans = "[00:10.72]今夜 我将那天的'萤火虫'\n[00:15.05]那便是我说爱你的方式\n[00:45.90]这条误差超过容差不应匹配\n";
    let synced = merge_bilingual(orig, Some(trans));
    assert_eq!(synced.lines.len(), 3);
    assert_eq!(synced.lines[0].start_ms, 10_500);
    assert_eq!(synced.lines[0].original, "이 밤 그날의 '반딧불'을");
    assert_eq!(
        synced.lines[0].translation.as_deref(),
        Some("今夜 我将那天的'萤火虫'")
    );
    assert_eq!(synced.lines[1].start_ms, 15_200);
    assert_eq!(
        synced.lines[1].translation.as_deref(),
        Some("那便是我说爱你的方式")
    );
    assert_eq!(synced.lines[2].start_ms, 45_000);
    assert!(synced.lines[2].translation.is_none());
    assert_eq!(
        decode_html_entities("I&#39;m &apos;ok&apos;&#10;line2 &amp;apos;"),
        "I'm 'ok'\nline2 &apos;"
    );
}

#[test]
fn converts_qq_verbatim_lines_to_common_lrc() {
    let qrc = "[1250,2400]你(1250,300)好(1550,400)世界(1950,500)\n[4000,1000]//\n";
    let lrc = convert_qq_verbatim_to_lrc(qrc);
    let merged = merge_bilingual(&lrc, None);
    assert_eq!(merged.lines.len(), 1);
    assert_eq!(merged.lines[0].start_ms, 1_250);
    assert_eq!(merged.lines[0].original, "你好世界");
}

#[test]
fn saturates_extreme_timestamps_without_overflow() {
    let raw = "[999999999999999:99.999]Extreme timestamp line\n";
    let entries = parse_lrc_entries(raw);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].1, "Extreme timestamp line");
}
