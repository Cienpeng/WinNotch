use super::*;

#[test]
fn fingerprint_normalizes_app_and_trims_fields() {
    let a = track_fingerprint("QQMusic.exe", " 晴天 ", "周杰伦", "叶惠美");
    let b = track_fingerprint("qqmusic.exe", "晴天", "周杰伦", "叶惠美");
    assert_eq!(a, b);
    assert!(has_meaningful_metadata("晴天", "", ""));
    assert!(!has_meaningful_metadata("  ", "", "\t"));
}

#[test]
fn cache_deduplicates_and_handles_delayed_thumbnail() {
    let mut cache = ThumbnailCache::new();
    let fp1 = track_fingerprint("QQMusic.exe", "晴天", "周杰伦", "叶惠美");
    let fp2 = track_fingerprint("QQMusic.exe", "七里香", "周杰伦", "七里香");

    cache.on_track_changed(&fp1);
    assert!(!cache.should_fetch(&fp1, false));
    assert!(cache.should_fetch(&fp1, true));

    cache.mark_in_flight(fp1.clone());
    assert!(!cache.should_fetch(&fp1, true));

    cache.store(fp1.clone(), Some(Arc::from([1, 2, 3, 4])));
    assert!(!cache.should_fetch(&fp1, true));
    assert_eq!(
        cache.current_bytes_for(&fp1).as_deref(),
        Some(&[1, 2, 3, 4][..])
    );

    cache.on_track_changed(&fp2);
    assert_eq!(cache.current_bytes_for(&fp2), None);
    assert!(cache.should_fetch(&fp2, true));
}
