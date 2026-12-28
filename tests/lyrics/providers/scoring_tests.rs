use super::*;

#[test]
fn demotes_live_remix_cover_variants_and_rejects_large_duration_gap() {
    let q = TrackQuery::new("34+35", "Ariana Grande").with_duration_ms(173_710);
    let sc = |t: &str, d: u64| score_candidate(&q, t, &["Ariana Grande"], Some(d));
    let (s, e, l) = (
        sc("34+35", 174_000).expect("studio"),
        sc("34+35 (Explicit)", 173_800).expect("explicit"),
        sc("34+35 (live from Vevo|Explicit)", 174_000).expect("live"),
    );
    assert!(s > e && e > l + 80);
    assert!(sc("34+35 (live)", 60_000).is_none());
    assert!(s > sc("34+35 (伴奏)", 173_710).expect("inst") + 80);

    let live_q = TrackQuery::new("34+35 (Live)", "Ariana Grande").with_duration_ms(174_000);
    assert_eq!(version_penalty(&live_q, "34+35 (Live)"), 0);
}

#[test]
fn relaxed_scoring_matches_featured_bilingual_and_punctuation_titles() {
    let q = TrackQuery::new("Time (Feat. 라도)", "Trouble Maker");
    let check = |t: &str, a: &[&str]| score_candidate(&q, t, a, Some(209_000)).is_some();
    assert!(check("Time (Feat. 라도)", &["Trouble Maker", "라도"]));
    assert!(check("시간 (Time)", &["Trouble Maker"]));
    assert!(check("Time - Remix", &["Trouble Maker"]));

    let punct = TrackQuery::new("Don't Stop!", "Artist A / Artist B").with_duration_ms(200_000);
    assert!(score_candidate(&punct, "Dont Stop", &["Artist B"], Some(210_000)).is_some());
    assert!(score_candidate(&punct, "Other", &["Artist A"], Some(200_000)).is_none());

    let kws = build_search_keywords(&q);
    assert_eq!(kws[0], "Time (Feat. 라도) Trouble Maker");
    assert!(kws.contains(&"Time Trouble Maker".to_owned()) && kws.contains(&"Time".to_owned()));
}

#[test]
fn strip_title_suffixes_handles_unicode_case_length_changes_without_panicking() {
    // 'İ' (U+0130, 2 bytes) lowercases to "i\u{307}" (3 bytes), and 'K' (U+212A, 3 bytes)
    // lowercases to "k" (1 byte). Slicing with ASCII lowercase must preserve UTF-8 boundaries.
    assert_eq!(strip_title_suffixes("İstanbul feat. Artist"), "İstanbul");
    assert_eq!(strip_title_suffixes("Kelvin ft. Guest"), "Kelvin");
    assert_eq!(strip_title_suffixes("İİİ FEAT. Someone"), "İİİ");
}
