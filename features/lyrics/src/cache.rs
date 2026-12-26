use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use common::sqlite::{
    SqlitePragmaOptions, apply_pragmas, count_table_readonly, reclaim_sqlite_space,
    reclaim_sqlite_space_if_fragmented,
};
use rusqlite::{Connection, OptionalExtension as _, params, params_from_iter};

use crate::{LyricsError, SyncedLyrics, TrackQuery, is_likely_non_chinese_lyrics};

/// Maximum number of cached tracks retained in SQLite (`last_accessed_at_ms` LRU eviction).
pub const MAX_CACHED_LYRICS: usize = 500;

const CACHE_SCHEMA_VERSION: i32 = 3;
/// Skip writing LRU touch timestamps if the entry was already accessed within this window.
const LRU_TOUCH_INTERVAL_MS: i64 = 3_600_000;
const FREELIST_RECLAIM_THRESHOLD_PAGES: i64 = 64;

const TABLE_SQL: &str = "
CREATE TABLE IF NOT EXISTS lyrics_cache (
    cache_key           TEXT PRIMARY KEY,
    title_norm          TEXT NOT NULL,
    artist_norm         TEXT NOT NULL,
    duration_bucket     INTEGER NOT NULL,
    source              TEXT NOT NULL,
    track_duration_ms   INTEGER,
    payload_json        TEXT NOT NULL,
    updated_at          INTEGER NOT NULL,
    last_accessed_at_ms INTEGER NOT NULL DEFAULT 0
);
";

const INDEX_V3_SQL: &str = "
CREATE INDEX IF NOT EXISTS idx_lyrics_lookup
    ON lyrics_cache (title_norm, artist_norm, duration_bucket);
DROP INDEX IF EXISTS idx_lyrics_lru;
CREATE INDEX IF NOT EXISTS idx_lyrics_lru
    ON lyrics_cache (last_accessed_at_ms ASC, updated_at ASC, cache_key ASC);
";

/// Thread-safe, cheaply cloneable SQLite lyric cache with LRU eviction and transactional migration.
#[derive(Clone)]
pub struct LyricCache {
    conn: Arc<Mutex<Connection>>,
    max_entries: usize,
    lru_touch_interval_ms: i64,
}

impl LyricCache {
    /// Opens or initializes the cache database at the given filesystem path.
    pub fn open(path: &Path) -> Result<Self, LyricsError> {
        Self::open_with_capacity(path, MAX_CACHED_LYRICS)
    }

    /// Opens or initializes the cache database with an explicit LRU entry cap.
    pub fn open_with_capacity(path: &Path, max_entries: usize) -> Result<Self, LyricsError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        }
        let conn =
            Connection::open(path).map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        Self::init_conn(conn, max_entries.max(1), LRU_TOUCH_INTERVAL_MS)
    }

    /// Opens the per-user local cache at `%LOCALAPPDATA%/WinNotch/lyrics.db`.
    pub fn open_default() -> Result<Self, LyricsError> {
        Self::open(&default_cache_path())
    }

    /// Counts cached lyric rows read-only without running DDL or mutating the WAL file.
    pub fn count_default_readonly() -> Result<usize, LyricsError> {
        Self::count_readonly(&default_cache_path())
    }

    /// Counts cached lyric rows at `path` in read-only mode (returns `0` if the file is missing).
    pub fn count_readonly(path: &Path) -> Result<usize, LyricsError> {
        Ok(count_table_readonly(path, "lyrics_cache").unwrap_or(0))
    }

    /// Creates an isolated in-memory SQLite cache (primarily for unit tests).
    pub fn open_in_memory() -> Result<Self, LyricsError> {
        Self::open_in_memory_with_capacity(MAX_CACHED_LYRICS)
    }

    /// Creates an isolated in-memory SQLite cache with an explicit LRU entry cap (tests).
    pub fn open_in_memory_with_capacity(max_entries: usize) -> Result<Self, LyricsError> {
        let conn = Connection::open_in_memory()
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        Self::init_conn(conn, max_entries.max(1), 0)
    }

    fn init_conn(
        mut conn: Connection,
        max_entries: usize,
        lru_touch_interval_ms: i64,
    ) -> Result<Self, LyricsError> {
        apply_pragmas(&conn, SqlitePragmaOptions::default())
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        conn.execute_batch(TABLE_SQL)
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        migrate_schema(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            max_entries,
            lru_touch_interval_ms,
        })
    }

    /// Returns the total number of cached lyric rows currently stored.
    pub fn count(&self) -> Result<usize, LyricsError> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| LyricsError::CacheFailed("sqlite lock poisoned".to_owned()))?;
        let count: i64 = conn
            .prepare_cached("SELECT COUNT(*) FROM lyrics_cache")
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?
            .query_row([], |row| row.get(0))
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        Ok(count.max(0) as usize)
    }

    /// Reads cached lyrics and its primary `cache_key` by exact key or adjacent 2s bucket,
    /// bumping `last_accessed_at_ms` on cache hit.
    pub fn get_with_key(
        &self,
        query: &TrackQuery,
    ) -> Result<Option<(String, SyncedLyrics)>, LyricsError> {
        let title_norm = query.normalized_title();
        if title_norm.is_empty() {
            return Ok(None);
        }
        let artist_norm = query.normalized_artist();
        let bucket = query.duration_bucket();
        let exact_key = format!("{title_norm}::{artist_norm}::{bucket}");

        let conn = self
            .conn
            .lock()
            .map_err(|_| LyricsError::CacheFailed("sqlite lock poisoned".to_owned()))?;

        let exact: Option<(String, String, i64)> = conn
            .prepare_cached(
                "SELECT cache_key, payload_json, last_accessed_at_ms
                 FROM lyrics_cache WHERE cache_key = ?1 LIMIT 1",
            )
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?
            .query_row(params![exact_key], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .optional()
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;

        let row = if exact.is_some() {
            exact
        } else if bucket > 0 {
            conn.prepare_cached(
                "SELECT cache_key, payload_json, last_accessed_at_ms FROM lyrics_cache
                 WHERE title_norm = ?1 AND artist_norm = ?2
                   AND duration_bucket BETWEEN ?3 AND ?4
                 ORDER BY ABS(duration_bucket - ?5), updated_at DESC
                 LIMIT 1",
            )
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?
            .query_row(
                params![title_norm, artist_norm, bucket - 1, bucket + 1, bucket],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?
        } else {
            conn.prepare_cached(
                "SELECT cache_key, payload_json, last_accessed_at_ms FROM lyrics_cache
                 WHERE title_norm = ?1 AND artist_norm = ?2
                 ORDER BY updated_at DESC
                 LIMIT 1",
            )
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?
            .query_row(params![title_norm, artist_norm], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .optional()
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?
        };

        let Some((cache_key, json, last_accessed)) = row else {
            return Ok(None);
        };
        match serde_json::from_str::<SyncedLyrics>(&json) {
            Ok(parsed) => {
                let now_ms = common::current_time_ms();
                if now_ms.saturating_sub(last_accessed) >= self.lru_touch_interval_ms
                    && let Ok(touch_ms) = next_access_ms(&conn)
                    && let Err(err) = conn
                        .prepare_cached(
                            "UPDATE lyrics_cache SET last_accessed_at_ms = ?1 WHERE cache_key = ?2",
                        )
                        .and_then(|mut stmt| stmt.execute(params![touch_ms, cache_key]))
                {
                    tracing::debug!(%cache_key, ?err, "[lyrics] failed to bump LRU timestamp");
                }
                Ok(Some((cache_key, parsed)))
            }
            Err(err) => {
                tracing::warn!(%cache_key, ?err, "[lyrics] corrupt cache JSON, deleting row");
                let _ = conn
                    .prepare_cached("DELETE FROM lyrics_cache WHERE cache_key = ?1")
                    .and_then(|mut stmt| stmt.execute(params![cache_key]));
                Ok(None)
            }
        }
    }

    /// Reads cached lyrics matching `query` by exact key or adjacent 2-second bucket.
    pub fn get(&self, query: &TrackQuery) -> Result<Option<SyncedLyrics>, LyricsError> {
        Ok(self.get_with_key(query)?.map(|(_, lyrics)| lyrics))
    }

    /// Deletes a specific cache entry by primary `cache_key` (used for dirty-cache healing).
    pub fn delete_by_key(&self, cache_key: &str) -> Result<bool, LyricsError> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| LyricsError::CacheFailed("sqlite lock poisoned".to_owned()))?;
        let rows = conn
            .prepare_cached("DELETE FROM lyrics_cache WHERE cache_key = ?1")
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?
            .execute(params![cache_key])
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        if rows > 0 {
            reclaim_sqlite_space_if_fragmented(&conn, FREELIST_RECLAIM_THRESHOLD_PAGES);
        }
        Ok(rows > 0)
    }

    /// Removes all cached lyric entries, reclaims freed pages, and truncates the WAL file.
    pub fn clear_all(&self) -> Result<usize, LyricsError> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| LyricsError::CacheFailed("sqlite lock poisoned".to_owned()))?;
        let removed = conn
            .execute("DELETE FROM lyrics_cache", [])
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        reclaim_sqlite_space(&conn, true);
        Ok(removed)
    }

    /// Persists resolved lyrics and evicts the least-recently-accessed rows beyond `max_entries`.
    pub fn put(&self, query: &TrackQuery, lyrics: &SyncedLyrics) -> Result<(), LyricsError> {
        let title_norm = query.normalized_title();
        if title_norm.is_empty() || lyrics.lines.is_empty() {
            return Ok(());
        }
        let artist_norm = query.normalized_artist();
        let bucket = query.duration_bucket();
        let cache_key = format!("{title_norm}::{artist_norm}::{bucket}");
        let payload_json = serde_json::to_string(lyrics)
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        let updated_at = common::current_unix_secs() as i64;
        let track_dur = lyrics.track_duration_ms.map(|d| d as i64);

        let mut conn = self
            .conn
            .lock()
            .map_err(|_| LyricsError::CacheFailed("sqlite lock poisoned".to_owned()))?;
        let tx = conn
            .transaction()
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;

        let access_ms = next_access_ms(&tx)?;
        tx.prepare_cached(
            "INSERT OR REPLACE INTO lyrics_cache (
                cache_key, title_norm, artist_norm, duration_bucket,
                source, track_duration_ms, payload_json, updated_at, last_accessed_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?
        .execute(params![
            cache_key,
            title_norm,
            artist_norm,
            bucket,
            lyrics.source,
            track_dur,
            payload_json,
            updated_at,
            access_ms,
        ])
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;

        let total: i64 = tx
            .prepare_cached("SELECT COUNT(*) FROM lyrics_cache")
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?
            .query_row([], |row| row.get(0))
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        let excess = (total.max(0) as usize).saturating_sub(self.max_entries);
        if excess > 0 {
            tx.prepare_cached(
                "DELETE FROM lyrics_cache
                 WHERE cache_key IN (
                     SELECT cache_key FROM lyrics_cache
                     ORDER BY last_accessed_at_ms ASC, updated_at ASC, cache_key ASC
                     LIMIT ?1
                 )",
            )
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?
            .execute(params![excess as i64])
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        }

        tx.commit()
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        if excess > 0 {
            reclaim_sqlite_space_if_fragmented(&conn, FREELIST_RECLAIM_THRESHOLD_PAGES);
        }
        Ok(())
    }
}

fn migrate_schema(conn: &mut Connection) -> Result<(), LyricsError> {
    let version: i32 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
    if version >= CACHE_SCHEMA_VERSION {
        return Ok(());
    }

    if version < 2 {
        ensure_lru_column(conn)?;
        run_schema_upgrade_v2(conn)?;
    }

    let tx = conn
        .transaction()
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
    tx.execute_batch(INDEX_V3_SQL)
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
    tx.execute_batch(&format!("PRAGMA user_version = {CACHE_SCHEMA_VERSION};"))
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
    tx.commit()
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
    Ok(())
}

fn ensure_lru_column(conn: &Connection) -> Result<(), LyricsError> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(lyrics_cache)")
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
    let cols = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;

    let mut has_lru = false;
    for col in cols {
        if col.map_err(|err| LyricsError::CacheFailed(err.to_string()))? == "last_accessed_at_ms" {
            has_lru = true;
            break;
        }
    }
    drop(stmt);

    if !has_lru {
        conn.execute_batch(
            "ALTER TABLE lyrics_cache ADD COLUMN last_accessed_at_ms INTEGER NOT NULL DEFAULT 0;
             UPDATE lyrics_cache SET last_accessed_at_ms = updated_at * 1000
             WHERE last_accessed_at_ms = 0;",
        )
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
    }
    Ok(())
}

fn run_schema_upgrade_v2(conn: &mut Connection) -> Result<(), LyricsError> {
    let tx = conn
        .transaction()
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;

    let purged_lrclib = tx
        .execute(
            "DELETE FROM lyrics_cache WHERE LOWER(source) = 'lrclib'",
            [],
        )
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;

    let stale_keys: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT cache_key, payload_json FROM lyrics_cache")
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        let mut keys = Vec::new();
        for row in rows {
            let (key, json) = row.map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
            let purge = match serde_json::from_str::<SyncedLyrics>(&json) {
                Ok(parsed) => !parsed.has_translation() && is_likely_non_chinese_lyrics(&parsed),
                Err(_) => true,
            };
            if purge {
                keys.push(key);
            }
        }
        keys
    };

    let purged_untranslated = stale_keys.len();
    const CHUNK_SIZE: usize = 100;
    for chunk in stale_keys.chunks(CHUNK_SIZE) {
        let placeholders = vec!["?"; chunk.len()].join(", ");
        let sql = format!("DELETE FROM lyrics_cache WHERE cache_key IN ({placeholders})");
        tx.execute(&sql, params_from_iter(chunk.iter()))
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
    }

    tx.execute_batch("PRAGMA user_version = 2;")
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
    tx.commit()
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;

    if purged_lrclib > 0 || purged_untranslated > 0 {
        tracing::info!(
            purged_lrclib,
            purged_untranslated,
            "[lyrics] upgraded cache schema to v2"
        );
    }
    Ok(())
}

fn next_access_ms(conn: &Connection) -> Result<i64, LyricsError> {
    let max_ts: i64 = conn
        .prepare_cached("SELECT COALESCE(MAX(last_accessed_at_ms), 0) FROM lyrics_cache")
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?
        .query_row([], |row| row.get(0))
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
    Ok(common::current_time_ms().max(max_ts.saturating_add(1)))
}

fn default_cache_path() -> PathBuf {
    common::default_data_dir().join("lyrics.db")
}

#[cfg(test)]
#[path = "../../../tests/lyrics/cache_tests.rs"]
mod tests;
