use super::*;

#[test]
fn live_snapshot_applies_graceful_fallbacks_for_empty_fields() {
    let snap = MediaSnapshot::new("QQMusic.exe", "  ", "");
    let display = from_live_snapshot(&snap, &TrackLyricsState::Idle, None, Instant::now());
    assert_eq!(display.title, "未知曲目");
    assert_eq!(display.artist, "未知艺术家");
    assert_eq!(display.primary_line, "未知曲目");
    assert_eq!(display.secondary_line, None);
    assert_eq!(display.source_label, "QQ音乐");
}

#[test]
fn live_snapshot_switches_to_bilingual_or_single_line_and_rejects_mismatch() {
    let snap = MediaSnapshot::new("QQMusic.exe", "밤편지", "IU").with_duration_ms(180_000);
    let fp = snap.track_fingerprint().to_owned();
    let lyrics = Arc::new(
        lyrics::SyncedLyrics::new(vec![
            lyrics::LyricLine::new(0, "이 밤").with_translation("今夜"),
        ])
        .with_track_duration_ms(Some(181_000)),
    );
    let ready = TrackLyricsState::Ready {
        fingerprint: fp.clone(),
        lyrics,
    };
    let display = from_live_snapshot(&snap, &ready, None, Instant::now());
    assert_eq!(display.primary_line, "이 밤");
    assert_eq!(display.secondary_line.as_deref(), Some("今夜"));

    let bad_dur = Arc::new(
        lyrics::SyncedLyrics::new(vec![lyrics::LyricLine::new(0, "Mismatch")])
            .with_track_duration_ms(Some(220_000)),
    );
    let bad_state = TrackLyricsState::Ready {
        fingerprint: fp,
        lyrics: bad_dur,
    };
    let fallback = from_live_snapshot(&snap, &bad_state, None, Instant::now());
    assert_eq!(fallback.primary_line, "밤편지 - IU");
    assert_eq!(fallback.secondary_line, None);
}

#[test]
fn invalidate_then_disable_or_no_session_clears_cached_display() {
    let now = Instant::now();
    let snap = MediaSnapshot::new("QQMusic.exe", "夜曲", "周杰伦").with_duration_ms(180_000);
    let fp = snap.track_fingerprint().to_owned();
    let lyrics = Arc::new(
        lyrics::SyncedLyrics::new(vec![lyrics::LyricLine::new(0, "一群嗜血的蚂蚁")])
            .with_track_duration_ms(Some(180_000)),
    );
    let ready = TrackLyricsState::Ready {
        fingerprint: fp,
        lyrics,
    };
    let session = media_smtc::MediaSessionState::Active(snap);
    #[cfg(debug_assertions)]
    let mock = MockPlaybackState::default();

    let mut cache = CachedMediaDisplay::default();
    let active = cache.get_or_update(
        true,
        &session,
        &ready,
        None,
        #[cfg(debug_assertions)]
        false,
        #[cfg(debug_assertions)]
        &mock,
        now,
    );
    assert_eq!(active.primary_line, "一群嗜血的蚂蚁");

    // Regression test: invalidate() sets key = None before get_or_update(false, ...).
    cache.invalidate();
    let disabled = cache.get_or_update(
        false,
        &session,
        &ready,
        None,
        #[cfg(debug_assertions)]
        true,
        #[cfg(debug_assertions)]
        &mock,
        now,
    );
    assert_eq!(disabled.primary_line, "未知曲目");
    assert_eq!(disabled.secondary_line, None);

    // Re-populate then verify invalidate() + NoSession also clears display.
    let _ = cache.get_or_update(
        true,
        &session,
        &ready,
        None,
        #[cfg(debug_assertions)]
        false,
        #[cfg(debug_assertions)]
        &mock,
        now,
    );
    cache.invalidate();
    let cleared = cache.get_or_update(
        true,
        &media_smtc::MediaSessionState::NoSession,
        &TrackLyricsState::Idle,
        None,
        #[cfg(debug_assertions)]
        false,
        #[cfg(debug_assertions)]
        &mock,
        now,
    );
    assert_eq!(cleared.primary_line, "未知曲目");
    assert_eq!(cleared.secondary_line, None);
}
