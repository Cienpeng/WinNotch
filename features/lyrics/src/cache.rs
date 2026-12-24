use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags, OptionalExtension as _, params};

use crate::{LyricsError, SyncedLyrics, TrackQuery, is_likely_non_chinese_lyrics};

/// Maximum number of cached tracks retained in SQLite (`last_accessed_at_ms` LRU eviction).
pub const MAX_CACHED_LYRICS: usize = 500;

const CACHE_SCHEMA_VERSION: i32 = 2;
/// Skip writing LRU touch timestamps if the entry was already accessed within this window.
const LRU_TOUCH_INTERVAL_MS: i64 = 3_600_000;

const PRAGMA_SQL: &str = "
PRAGMA auto_vacuum = INCREMENTAL;
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA busy_timeout = 5000;
PRAGMA cache_size = -512;
PRAGMA temp_store = MEMORY;
PRAGMA wal_autocheckpoint = 16;
PRAGMA journal_size_limit = 65536;
";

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

const INDEX_SQL: &str = "
CREATE INDEX IF NOT EXISTS idx_lyrics_lookup
    ON lyrics_cache (title_norm, artist_norm, duration_bucket);
CREATE INDEX IF NOT EXISTS idx_lyrics_lru
    ON lyrics_cache (last_accessed_at_ms ASC);
";

/// Thread-safe SQLite lyric cache with LRU capacity eviction and schema self-migration.
pub struct LyricCache {
    conn: Mutex<Connection>,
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
        if !path.is_file() {
            return Ok(0);
        }
        let query_count = |conn: &Connection| -> Result<usize, LyricsError> {
            let count: i64 = conn
                .query_row("SELECT COUNT(*) FROM lyrics_cache", [], |row| row.get(0))
                .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
            Ok(count.max(0) as usize)
        };
        if let Ok(conn) = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) && let Ok(count) = query_count(&conn)
        {
            return Ok(count);
        }
        let uri = format!(
            "file:{}?mode=ro&immutable=1",
            path.to_string_lossy().replace('\\', "/")
        );
        let conn = Connection::open_with_flags(
            uri,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_URI
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        query_count(&conn)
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
        conn: Connection,
        max_entries: usize,
        lru_touch_interval_ms: i64,
    ) -> Result<Self, LyricsError> {
        conn.execute_batch(PRAGMA_SQL)
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        conn.execute_batch(TABLE_SQL)
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        ensure_lru_column(&conn)?;
        conn.execute_batch(INDEX_SQL)
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        run_schema_upgrade(&conn)?;
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        Ok(Self {
            conn: Mutex::new(conn),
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
            .query_row("SELECT COUNT(*) FROM lyrics_cache", [], |row| row.get(0))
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
            .query_row(
                "SELECT cache_key, payload_json, last_accessed_at_ms FROM lyrics_cache WHERE cache_key = ?1 LIMIT 1",
                params![exact_key],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;

        let row = if exact.is_some() {
            exact
        } else if bucket > 0 {
            conn.query_row(
                "SELECT cache_key, payload_json, last_accessed_at_ms FROM lyrics_cache
                 WHERE title_norm = ?1 AND artist_norm = ?2
                   AND duration_bucket BETWEEN ?3 AND ?4
                 ORDER BY ABS(duration_bucket - ?5), updated_at DESC
                 LIMIT 1",
                params![title_norm, artist_norm, bucket - 1, bucket + 1, bucket],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?
        } else {
            conn.query_row(
                "SELECT cache_key, payload_json, last_accessed_at_ms FROM lyrics_cache
                 WHERE title_norm = ?1 AND artist_norm = ?2
                 ORDER BY updated_at DESC
                 LIMIT 1",
                params![title_norm, artist_norm],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?
        };

        let Some((cache_key, json, last_accessed)) = row else {
            return Ok(None);
        };
        match serde_json::from_str::<SyncedLyrics>(&json) {
            Ok(parsed) => {
                let now_ms = current_time_ms();
                if now_ms.saturating_sub(last_accessed) >= self.lru_touch_interval_ms
                    && let Ok(touch_ms) = next_access_ms(&conn)
                    && let Err(err) = conn.execute(
                        "UPDATE lyrics_cache SET last_accessed_at_ms = ?1 WHERE cache_key = ?2",
                        params![touch_ms, cache_key],
                    )
                {
                    tracing::debug!(%cache_key, ?err, "[lyrics] failed to bump LRU timestamp");
                }
                Ok(Some((cache_key, parsed)))
            }
            Err(err) => {
                tracing::warn!(%cache_key, ?err, "[lyrics] corrupt cache JSON, deleting row");
                let _ = conn.execute(
                    "DELETE FROM lyrics_cache WHERE cache_key = ?1",
                    params![cache_key],
                );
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
            .execute(
                "DELETE FROM lyrics_cache WHERE cache_key = ?1",
                params![cache_key],
            )
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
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
        reclaim_sqlite_space(&conn);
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
        let updated_at = current_time_secs();
        let track_dur = lyrics.track_duration_ms.map(|d| d as i64);

        let mut conn = self
            .conn
            .lock()
            .map_err(|_| LyricsError::CacheFailed("sqlite lock poisoned".to_owned()))?;
        let tx = conn
            .transaction()
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;

        let access_ms = next_access_ms(&tx)?;
        tx.execute(
            "INSERT OR REPLACE INTO lyrics_cache (
                cache_key, title_norm, artist_norm, duration_bucket,
                source, track_duration_ms, payload_json, updated_at, last_accessed_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                cache_key,
                title_norm,
                artist_norm,
                bucket,
                lyrics.source,
                track_dur,
                payload_json,
                updated_at,
                access_ms,
            ],
        )
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;

        let total: i64 = tx
            .query_row("SELECT COUNT(*) FROM lyrics_cache", [], |row| row.get(0))
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        let excess = (total.max(0) as usize).saturating_sub(self.max_entries);
        if excess > 0 {
            tx.execute(
                "DELETE FROM lyrics_cache
                 WHERE cache_key IN (
                     SELECT cache_key FROM lyrics_cache
                     ORDER BY last_accessed_at_ms ASC, updated_at ASC, cache_key ASC
                     LIMIT ?1
                 )",
                params![excess as i64],
            )
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        }

        tx.commit()
            .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
        Ok(())
    }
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

fn run_schema_upgrade(conn: &Connection) -> Result<(), LyricsError> {
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
    if version >= CACHE_SCHEMA_VERSION {
        return Ok(());
    }

    let purged_lrclib = conn
        .execute(
            "DELETE FROM lyrics_cache WHERE LOWER(source) = 'lrclib'",
            [],
        )
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;

    let stale_keys: Vec<String> = {
        let mut stmt = conn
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
    for key in stale_keys {
        conn.execute(
            "DELETE FROM lyrics_cache WHERE cache_key = ?1",
            params![key],
        )
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
    }

    conn.execute_batch(&format!("PRAGMA user_version = {CACHE_SCHEMA_VERSION};"))
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;

    if purged_lrclib > 0 || purged_untranslated > 0 {
        tracing::info!(
            purged_lrclib,
            purged_untranslated,
            "[lyrics] upgraded cache schema to v{CACHE_SCHEMA_VERSION}"
        );
    }
    Ok(())
}

fn next_access_ms(conn: &Connection) -> Result<i64, LyricsError> {
    let max_ts: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(last_accessed_at_ms), 0) FROM lyrics_cache",
            [],
            |row| row.get(0),
        )
        .map_err(|err| LyricsError::CacheFailed(err.to_string()))?;
    Ok(current_time_ms().max(max_ts.saturating_add(1)))
}

fn default_cache_path() -> PathBuf {
    let base = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir);
    base.join("WinNotch").join("lyrics.db")
}

fn reclaim_sqlite_space(conn: &Connection) {
    let auto_vacuum: i64 = conn
        .query_row("PRAGMA auto_vacuum;", [], |row| row.get(0))
        .unwrap_or(0);
    let freelist: i64 = conn
        .query_row("PRAGMA freelist_count;", [], |row| row.get(0))
        .unwrap_or(0);
    if auto_vacuum != 2 && freelist > 0 {
        let _ = conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL; VACUUM;");
    } else if freelist > 0 {
        let _ = conn.execute_batch("PRAGMA incremental_vacuum;");
    }
    let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
}

fn current_time_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn current_time_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
#[path = "../../../tests/lyrics/cache_tests.rs"]
mod tests;
