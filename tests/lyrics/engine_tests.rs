use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::providers::LyricFuture;
use crate::{LyricLine, LyricsError};

struct StubProvider {
    name: &'static str,
    calls: AtomicUsize,
    result: Option<SyncedLyrics>,
}

impl LyricProvider for StubProvider {
    fn name(&self) -> &'static str {
        self.name
    }

    fn fetch<'a>(&'a self, query: &'a TrackQuery) -> LyricFuture<'a> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let out = self
            .result
            .clone()
            .and_then(|mut l| sanitize_and_validate(query, &mut l).ok().map(|()| l));
        Box::pin(async move { Ok::<_, LyricsError>(out) })
    }
}

fn valid_lines(prefix: &str, count: usize, step_ms: u64, with_translation: bool) -> Vec<LyricLine> {
    (0..count)
        .map(|i| {
            let line = LyricLine::new((i as u64 + 1) * step_ms, format!("{prefix} line {i}"));
            if with_translation {
                line.with_translation(format!("译文 {i}"))
            } else {
                line
            }
        })
        .collect()
}

#[tokio::test]
async fn prefers_domestic_bilingual_over_lrclib_for_english_and_heals_dirty_cache() {
    let cache = Arc::new(LyricCache::open_in_memory().expect("in-memory cache"));
    let query = TrackQuery::new("34+35", "Ariana Grande").with_duration_ms(173_710);
    let dirty_live = SyncedLyrics::new(vec![
        LyricLine::new(0, "34+35 (live from Vevo|Explicit) - Ariana Grande"),
        LyricLine::new(5_000, "Short line 1"),
        LyricLine::new(10_000, "Short line 2"),
    ])
    .with_source("qqmusic")
    .with_track_duration_ms(Some(50_000));
    cache.put(&query, &dirty_live).expect("seed dirty cache");

    // Even if lrclib is registered first, ordered_providers pushes it last as fallback.
    let lrclib = Arc::new(StubProvider {
        name: "lrclib",
        calls: AtomicUsize::new(0),
        result: Some(
            SyncedLyrics::new(valid_lines("lrclib", 8, 18_000, false))
                .with_source("lrclib")
                .with_track_duration_ms(Some(173_700)),
        ),
    });
    let qq = Arc::new(StubProvider {
        name: "qqmusic",
        calls: AtomicUsize::new(0),
        result: Some(
            SyncedLyrics::new(valid_lines("qq", 6, 20_000, true))
                .with_source("qqmusic")
                .with_track_duration_ms(Some(174_000)),
        ),
    });

    let engine =
        LyricEngine::with_components(Some(cache.clone()), vec![lrclib.clone(), qq.clone()]);
    let resolved = engine.resolve(&query).await.expect("healed via qqmusic");
    assert_eq!(resolved.source, "qqmusic");
    assert!(resolved.has_translation());
    assert_eq!(qq.calls.load(Ordering::Relaxed), 1);
    assert_eq!(lrclib.calls.load(Ordering::Relaxed), 0);

    let healed = cache.get(&query).expect("cache read").expect("replaced");
    assert_eq!(healed.source, "qqmusic");
}

#[tokio::test]
async fn non_chinese_untranslated_first_provider_falls_through_to_second_domestic_with_translation()
{
    let cache = Arc::new(LyricCache::open_in_memory().expect("in-memory cache"));
    let query = TrackQuery::new("Blinding Lights", "The Weeknd").with_duration_ms(200_000);

    let qq_plain = Arc::new(StubProvider {
        name: "qqmusic",
        calls: AtomicUsize::new(0),
        result: Some(
            SyncedLyrics::new(valid_lines(
                "Ooh I'm blinded by the lights",
                6,
                25_000,
                false,
            ))
            .with_source("qqmusic")
            .with_track_duration_ms(Some(200_000)),
        ),
    });
    let netease_bilingual = Arc::new(StubProvider {
        name: "netease",
        calls: AtomicUsize::new(0),
        result: Some(
            SyncedLyrics::new(valid_lines(
                "Ooh I'm blinded by the lights",
                6,
                25_000,
                true,
            ))
            .with_source("netease")
            .with_track_duration_ms(Some(200_100)),
        ),
    });
    let lrclib = Arc::new(StubProvider {
        name: "lrclib",
        calls: AtomicUsize::new(0),
        result: Some(
            SyncedLyrics::new(valid_lines("lrclib", 6, 25_000, false)).with_source("lrclib"),
        ),
    });

    let engine = LyricEngine::with_components(
        Some(cache.clone()),
        vec![qq_plain.clone(), netease_bilingual.clone(), lrclib.clone()],
    );
    let resolved = engine.resolve(&query).await.expect("resolved bilingual");
    assert_eq!(resolved.source, "netease");
    assert!(resolved.has_translation());
    assert_eq!(qq_plain.calls.load(Ordering::Relaxed), 1);
    assert_eq!(netease_bilingual.calls.load(Ordering::Relaxed), 1);
    assert_eq!(lrclib.calls.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn non_chinese_falls_back_to_first_domestic_when_second_also_untranslated() {
    let cache = Arc::new(LyricCache::open_in_memory().expect("in-memory cache"));
    let query = TrackQuery::new("Shape of You", "Ed Sheeran").with_duration_ms(200_000);

    let qq_plain = Arc::new(StubProvider {
        name: "qqmusic",
        calls: AtomicUsize::new(0),
        result: Some(
            SyncedLyrics::new(valid_lines(
                "The club isn't the best place",
                6,
                25_000,
                false,
            ))
            .with_source("qqmusic")
            .with_track_duration_ms(Some(200_000)),
        ),
    });
    let netease_plain = Arc::new(StubProvider {
        name: "netease",
        calls: AtomicUsize::new(0),
        result: Some(
            SyncedLyrics::new(valid_lines(
                "The club isn't the best place",
                6,
                25_000,
                false,
            ))
            .with_source("netease")
            .with_track_duration_ms(Some(200_000)),
        ),
    });
    let lrclib = Arc::new(StubProvider {
        name: "lrclib",
        calls: AtomicUsize::new(0),
        result: Some(
            SyncedLyrics::new(valid_lines("lrclib", 6, 25_000, false)).with_source("lrclib"),
        ),
    });

    let engine = LyricEngine::with_components(
        Some(cache),
        vec![qq_plain.clone(), netease_plain.clone(), lrclib.clone()],
    );
    let resolved = engine.resolve(&query).await.expect("resolved qqmusic");
    assert_eq!(resolved.source, "qqmusic");
    assert_eq!(qq_plain.calls.load(Ordering::Relaxed), 1);
    assert_eq!(netease_plain.calls.load(Ordering::Relaxed), 1);
    assert_eq!(lrclib.calls.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn chinese_track_stops_at_first_valid_domestic_without_probing_second() {
    let query = TrackQuery::new("晴天", "周杰伦").with_duration_ms(260_000);
    let qq_zh = Arc::new(StubProvider {
        name: "qqmusic",
        calls: AtomicUsize::new(0),
        result: Some(
            SyncedLyrics::new(valid_lines(
                "故事的小黄花 从出生那年就飘着",
                6,
                30_000,
                false,
            ))
            .with_source("qqmusic")
            .with_track_duration_ms(Some(260_000)),
        ),
    });
    let netease = Arc::new(StubProvider {
        name: "netease",
        calls: AtomicUsize::new(0),
        result: None,
    });
    let lrclib = Arc::new(StubProvider {
        name: "lrclib",
        calls: AtomicUsize::new(0),
        result: None,
    });

    let engine =
        LyricEngine::with_components(None, vec![qq_zh.clone(), netease.clone(), lrclib.clone()]);
    let resolved = engine.resolve(&query).await.expect("resolved qqmusic");
    assert_eq!(resolved.source, "qqmusic");
    assert_eq!(qq_zh.calls.load(Ordering::Relaxed), 1);
    assert_eq!(netease.calls.load(Ordering::Relaxed), 0);
    assert_eq!(lrclib.calls.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn follows_cjk_priority_and_rejects_short_or_truncated_without_caching() {
    let cache = Arc::new(LyricCache::open_in_memory().expect("in-memory cache"));
    let too_short = Arc::new(StubProvider {
        name: "qqmusic",
        calls: AtomicUsize::new(0),
        result: Some(
            SyncedLyrics::new(valid_lines("short", 3, 20_000, true)).with_source("qqmusic"),
        ),
    });
    let truncated = Arc::new(StubProvider {
        name: "netease",
        calls: AtomicUsize::new(0),
        result: Some(
            SyncedLyrics::new(valid_lines("trunc", 6, 5_000, true)).with_source("netease"),
        ),
    });
    let good_lrclib = Arc::new(StubProvider {
        name: "lrclib",
        calls: AtomicUsize::new(0),
        result: Some(
            SyncedLyrics::new(valid_lines("ok", 6, 25_000, false))
                .with_source("lrclib")
                .with_track_duration_ms(Some(180_500)),
        ),
    });

    let query = TrackQuery::new("温柔", "五月天").with_duration_ms(180_000);
    let engine = LyricEngine::with_components(
        Some(cache.clone()),
        vec![too_short.clone(), truncated.clone(), good_lrclib.clone()],
    );
    let hit = engine.resolve(&query).await.expect("falls back cleanly");
    assert_eq!(hit.source, "lrclib");
    assert_eq!(too_short.calls.load(Ordering::Relaxed), 1);
    assert_eq!(truncated.calls.load(Ordering::Relaxed), 1);
    assert_eq!(good_lrclib.calls.load(Ordering::Relaxed), 1);

    let only_bad = LyricEngine::with_components(Some(cache.clone()), vec![too_short]);
    let miss_query = TrackQuery::new("坏歌", "歌手").with_duration_ms(200_000);
    assert!(only_bad.resolve(&miss_query).await.is_none());
    assert!(cache.get(&miss_query).expect("cache ok").is_none());
}
