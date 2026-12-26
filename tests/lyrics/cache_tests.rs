use std::time::{SystemTime, UNIX_EPOCH};

use super::*;
use crate::LyricLine;

#[test]
fn sqlite_cache_stores_queries_and_deletes_by_key() {
    let cache = LyricCache::open_in_memory().expect("in-memory sqlite cache opens");
    let query = TrackQuery::new("  Through The Night ", "IU").with_duration_ms(253_000);
    let lyrics = SyncedLyrics::new(vec![
        LyricLine::new(10_000, "이 밤").with_translation("今夜"),
    ])
    .with_source("netease")
    .with_track_duration_ms(Some(253_200));

    cache.put(&query, &lyrics).expect("put succeeds");

    let (key, exact) = cache
        .get_with_key(&query)
        .expect("get succeeds")
        .expect("hit expected");
    assert_eq!(exact.source, "netease");
    assert_eq!(exact.lines[0].translation.as_deref(), Some("今夜"));

    let neighbor = TrackQuery::new("through the night", "iu").with_duration_ms(254_500);
    assert!(cache.get(&neighbor).expect("neighbor ok").is_some());

    assert!(cache.delete_by_key(&key).expect("delete succeeds"));
    assert!(cache.get(&query).expect("after delete").is_none());

    cache.put(&query, &lyrics).expect("re-put succeeds");
    assert_eq!(cache.clear_all().expect("clear_all succeeds"), 1);
    assert_eq!(cache.count().expect("count is zero"), 0);
}

#[test]
fn clear_all_truncates_wal_and_does_not_grow_on_repeat_calls() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    let db_path = std::env::temp_dir().join(format!("win_notch_lyrics_wal_{nanos}.db"));
    let wal_path = std::env::temp_dir().join(format!("win_notch_lyrics_wal_{nanos}.db-wal"));
    let shm_path = std::env::temp_dir().join(format!("win_notch_lyrics_wal_{nanos}.db-shm"));

    let cache = LyricCache::open(&db_path).expect("open disk cache");
    for i in 0..40 {
        let q = TrackQuery::new(format!("Track {i}"), "Artist");
        let lines: Vec<_> = (0..30)
            .map(|j| LyricLine::new(j * 1000, format!("line {i}-{j} padding payload text")))
            .collect();
        let lyrics = SyncedLyrics::new(lines).with_source("qqmusic");
        cache.put(&q, &lyrics).expect("seed row");
    }

    let before_wal = std::fs::metadata(&wal_path).map_or(0, |m| m.len());
    assert!(before_wal > 0);

    let removed = cache.clear_all().expect("first clear_all");
    assert_eq!(removed, 40);
    let after_first_wal = std::fs::metadata(&wal_path).map_or(0, |m| m.len());
    let after_first_db = std::fs::metadata(&db_path).map_or(0, |m| m.len());
    assert_eq!(after_first_wal, 0, "WAL must be truncated after clear_all");
    assert_eq!(
        LyricCache::count_readonly(&db_path).expect("readonly count"),
        0
    );

    // Repeating clear_all on an empty database must never grow either file.
    assert_eq!(cache.clear_all().expect("second clear_all"), 0);
    let after_second_db = std::fs::metadata(&db_path).map_or(0, |m| m.len());
    assert_eq!(std::fs::metadata(&wal_path).map_or(0, |m| m.len()), 0);
    assert!(
        after_second_db <= after_first_db,
        "db must not grow: {after_second_db} > {after_first_db}"
    );
    assert_eq!(cache.clear_all().expect("third clear_all"), 0);
    let after_third_db = std::fs::metadata(&db_path).map_or(0, |m| m.len());
    assert_eq!(std::fs::metadata(&wal_path).map_or(0, |m| m.len()), 0);
    assert!(
        after_third_db <= after_second_db,
        "db must not grow: {after_third_db} > {after_second_db}"
    );

    drop(cache);
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&wal_path);
    let _ = std::fs::remove_file(&shm_path);
}

#[test]
fn wal_size_stays_bounded_across_writes_and_lru_updates() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    let db_path = std::env::temp_dir().join(format!("win_notch_lyrics_bound_{nanos}.db"));
    let wal_path = std::env::temp_dir().join(format!("win_notch_lyrics_bound_{nanos}.db-wal"));
    let shm_path = std::env::temp_dir().join(format!("win_notch_lyrics_bound_{nanos}.db-shm"));

    let conn = Connection::open(&db_path).expect("open disk db");
    let cache = LyricCache::init_conn(conn, MAX_CACHED_LYRICS, 0).expect("init disk cache");

    for i in 0..60 {
        let q = TrackQuery::new(format!("Song {i}"), "Artist");
        let lines: Vec<_> = (0..60)
            .map(|j| {
                LyricLine::new(j * 1000, format!("original line {i}-{j} payload"))
                    .with_translation(format!("翻译行 {i}-{j} 内容"))
            })
            .collect();
        let lyrics = SyncedLyrics::new(lines).with_source("qqmusic");
        cache.put(&q, &lyrics).expect("seed row");
    }

    let wal_after_inserts = std::fs::metadata(&wal_path).map_or(0, |m| m.len());
    assert!(
        wal_after_inserts <= 2 * 1024 * 1024 + 128 * 1024,
        "WAL exceeded configured journal_size_limit after inserts: {wal_after_inserts}"
    );

    // Trigger LRU timestamp UPDATE on every row without calling clear_all.
    for i in 0..60 {
        let q = TrackQuery::new(format!("Song {i}"), "Artist");
        assert!(cache.get(&q).expect("get row").is_some());
    }

    let wal_after_touches = std::fs::metadata(&wal_path).map_or(0, |m| m.len());
    assert!(
        wal_after_touches <= 2 * 1024 * 1024 + 128 * 1024,
        "WAL exceeded configured journal_size_limit after LRU updates: {wal_after_touches}"
    );

    drop(cache);
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&wal_path);
    let _ = std::fs::remove_file(&shm_path);
}

#[test]
fn lru_evicts_least_recently_accessed_entry_when_exceeding_cap() {
    let cache = LyricCache::open_in_memory_with_capacity(3).expect("open capped cache");
    let qa = TrackQuery::new("Song A", "Artist");
    let qb = TrackQuery::new("Song B", "Artist");
    let qc = TrackQuery::new("Song C", "Artist");
    let qd = TrackQuery::new("Song D", "Artist");

    let sample =
        |tag: &str| SyncedLyrics::new(vec![LyricLine::new(1_000, tag)]).with_source("qqmusic");
    cache.put(&qa, &sample("A")).expect("put A");
    cache.put(&qb, &sample("B")).expect("put B");
    cache.put(&qc, &sample("C")).expect("put C");
    assert_eq!(cache.count().expect("count 3"), 3);

    // Accessing A bumps its LRU timestamp ahead of B and C, making B the oldest.
    assert!(cache.get(&qa).expect("hit A").is_some());

    cache.put(&qd, &sample("D")).expect("put D");
    assert_eq!(cache.count().expect("still capped at 3"), 3);
    assert!(cache.get(&qb).expect("read B").is_none());
    assert!(cache.get(&qa).expect("read A").is_some());
    assert!(cache.get(&qc).expect("read C").is_some());
    assert!(cache.get(&qd).expect("read D").is_some());
}

#[test]
fn upgrades_legacy_v0_table_adds_lru_column_and_purges_lrclib_and_untranslated_foreign() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    let db_path = std::env::temp_dir().join(format!("win_notch_lyrics_v0_{nanos}.db"));
    {
        let conn = Connection::open(&db_path).expect("open legacy db");
        conn.execute_batch(
            "CREATE TABLE lyrics_cache (
                cache_key TEXT PRIMARY KEY,
                title_norm TEXT NOT NULL,
                artist_norm TEXT NOT NULL,
                duration_bucket INTEGER NOT NULL,
                source TEXT NOT NULL,
                track_duration_ms INTEGER,
                payload_json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );",
        )
        .expect("create v0 table");

        let insert = |key: &str, title: &str, src: &str, payload: &SyncedLyrics| {
            let json = serde_json::to_string(payload).expect("serialize");
            conn.execute(
                "INSERT INTO lyrics_cache (cache_key, title_norm, artist_norm, duration_bucket, source, track_duration_ms, payload_json, updated_at)
                 VALUES (?1, ?2, 'artist', 100, ?3, 200000, ?4, 1700000000)",
                params![key, title, src, json],
            )
            .expect("seed v0 row");
        };

        insert(
            "en_lrc::artist::100",
            "en_lrc",
            "lrclib",
            &SyncedLyrics::new(vec![LyricLine::new(1_000, "English song")]).with_source("lrclib"),
        );
        insert(
            "en_qq_plain::artist::100",
            "en_qq_plain",
            "qqmusic",
            &SyncedLyrics::new(vec![LyricLine::new(1_000, "Another English song")])
                .with_source("qqmusic"),
        );
        insert(
            "en_qq_bi::artist::100",
            "en_qq_bi",
            "qqmusic",
            &SyncedLyrics::new(vec![
                LyricLine::new(1_000, "English bilingual").with_translation("英文双语"),
            ])
            .with_source("qqmusic"),
        );
        insert(
            "zh_qq::artist::100",
            "zh_qq",
            "qqmusic",
            &SyncedLyrics::new(vec![LyricLine::new(1_000, "天青色等烟雨而我在等你")])
                .with_source("qqmusic"),
        );
    }

    let upgraded = LyricCache::open(&db_path).expect("upgrade legacy db");
    assert_eq!(upgraded.count().expect("2 rows survive"), 2);
    assert!(
        upgraded
            .get(&TrackQuery::new("en_lrc", "artist"))
            .expect("q")
            .is_none()
    );
    assert!(
        upgraded
            .get(&TrackQuery::new("en_qq_plain", "artist"))
            .expect("q")
            .is_none()
    );
    assert!(
        upgraded
            .get(&TrackQuery::new("en_qq_bi", "artist"))
            .expect("q")
            .is_some()
    );
    assert!(
        upgraded
            .get(&TrackQuery::new("zh_qq", "artist"))
            .expect("q")
            .is_some()
    );

    // New v2 lrclib fallback entry must NOT be purged on subsequent opens.
    let new_lrc = TrackQuery::new("rare_indie", "artist");
    upgraded
        .put(
            &new_lrc,
            &SyncedLyrics::new(vec![LyricLine::new(1_000, "Rare indie song")])
                .with_source("lrclib"),
        )
        .expect("put new lrclib");
    drop(upgraded);

    let reopened = LyricCache::open(&db_path).expect("reopen v2 db");
    assert!(reopened.get(&new_lrc).expect("q").is_some());
    drop(reopened);
    let _ = std::fs::remove_file(&db_path);
}
