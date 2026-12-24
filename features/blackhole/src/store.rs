use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, OpenFlags, params};

use crate::model::{current_time_ms, deduplicate_paths_with_keys, probe_file_with_key};
use crate::{BlackholeError, IngestSummary, StashedFile};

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

const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS stashed_files (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    path_key    TEXT NOT NULL UNIQUE,
    path        TEXT NOT NULL,
    name        TEXT NOT NULL,
    size_bytes  INTEGER NOT NULL,
    is_dir      INTEGER NOT NULL,
    ext         TEXT,
    added_at_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_stashed_added_at
    ON stashed_files (added_at_ms DESC, id DESC);
";

/// Thread-safe zero-copy SQLite index service for the File Blackhole.
///
/// Only stores file paths and metadata — never copies original file contents.
#[derive(Clone)]
pub struct BlackholeService {
    conn: Arc<Mutex<Connection>>,
}

impl BlackholeService {
    /// Opens or initializes the blackhole SQLite index at the given path.
    pub fn open(path: &Path) -> Result<Self, BlackholeError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        }
        let conn =
            Connection::open(path).map_err(|err| BlackholeError::Storage(err.to_string()))?;
        Self::init_conn(conn)
    }

    /// Opens the per-user blackhole index at `%LOCALAPPDATA%/WinNotch/blackhole.db`.
    pub fn open_default() -> Result<Self, BlackholeError> {
        let base = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir);
        let path: PathBuf = base.join("WinNotch").join("blackhole.db");
        Self::open(&path)
    }

    /// Counts stashed index rows at the default DB path read-only without mutating WAL.
    pub fn count_default_readonly() -> Result<usize, BlackholeError> {
        let base = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir);
        Self::count_readonly(&base.join("WinNotch").join("blackhole.db"))
    }

    /// Counts stashed index rows at `path` in read-only mode (returns `0` if missing).
    pub fn count_readonly(path: &Path) -> Result<usize, BlackholeError> {
        if !path.is_file() {
            return Ok(0);
        }
        let query_count = |conn: &Connection| -> Result<usize, BlackholeError> {
            let count: i64 = conn
                .query_row("SELECT COUNT(*) FROM stashed_files", [], |row| row.get(0))
                .map_err(|err| BlackholeError::Storage(err.to_string()))?;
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
        .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        query_count(&conn)
    }

    /// Creates an isolated in-memory SQLite index (primarily for unit tests).
    pub fn open_in_memory() -> Result<Self, BlackholeError> {
        let conn =
            Connection::open_in_memory().map_err(|err| BlackholeError::Storage(err.to_string()))?;
        Self::init_conn(conn)
    }

    fn init_conn(conn: Connection) -> Result<Self, BlackholeError> {
        conn.execute_batch(PRAGMA_SQL)
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        conn.execute_batch(SCHEMA_SQL)
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Ingests dropped file/directory paths as zero-copy index entries.
    ///
    /// Duplicate paths update their metadata and bump `added_at_ms` so they move to the top.
    pub fn ingest_paths(&self, paths: &[PathBuf]) -> Result<IngestSummary, BlackholeError> {
        let unique = deduplicate_paths_with_keys(paths);
        if unique.is_empty() {
            let total_count = self.count()?;
            return Ok(IngestSummary {
                total_processed: 0,
                inserted: 0,
                updated: 0,
                total_count,
            });
        }

        let probed: Vec<_> = unique
            .into_iter()
            .filter_map(|(p, key)| probe_file_with_key(&p, key))
            .collect();
        if probed.is_empty() {
            let total_count = self.count()?;
            return Ok(IngestSummary {
                total_processed: 0,
                inserted: 0,
                updated: 0,
                total_count,
            });
        }

        let mut conn = self
            .conn
            .lock()
            .map_err(|_| BlackholeError::Storage("sqlite lock poisoned".to_owned()))?;
        let tx = conn
            .transaction()
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;

        let max_ts: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(added_at_ms), 0) FROM stashed_files",
                [],
                |row| row.get(0),
            )
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        let mut ts = current_time_ms().max(max_ts.saturating_add(1));

        let mut inserted = 0usize;
        let mut updated = 0usize;
        for entry in probed {
            let is_dir_int = i64::from(entry.is_dir);
            let size_i64 = i64::try_from(entry.size_bytes).unwrap_or(i64::MAX);
            let existed: bool = tx
                .query_row(
                    "SELECT 1 FROM stashed_files WHERE path_key = ?1",
                    params![entry.path_key],
                    |_| Ok(true),
                )
                .unwrap_or(false);
            tx.execute(
                "INSERT INTO stashed_files (
                    path_key, path, name, size_bytes, is_dir, ext, added_at_ms
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(path_key) DO UPDATE SET
                     path = excluded.path,
                     name = excluded.name,
                     size_bytes = excluded.size_bytes,
                     is_dir = excluded.is_dir,
                     ext = excluded.ext,
                     added_at_ms = excluded.added_at_ms",
                params![
                    entry.path_key,
                    entry.path,
                    entry.name,
                    size_i64,
                    is_dir_int,
                    entry.ext,
                    ts,
                ],
            )
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
            if existed {
                updated += 1;
            } else {
                inserted += 1;
            }
            ts = ts.saturating_add(1);
        }

        let total_count: i64 = tx
            .query_row("SELECT COUNT(*) FROM stashed_files", [], |row| row.get(0))
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        tx.commit()
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;

        Ok(IngestSummary {
            total_processed: inserted + updated,
            inserted,
            updated,
            total_count: total_count.max(0) as usize,
        })
    }

    /// Lists all stashed entries ordered newest-first while refreshing each path's `exists` status
    /// strictly **after** releasing the SQLite mutex so slow network drives never block DB access.
    pub fn list_files(&self) -> Result<Vec<StashedFile>, BlackholeError> {
        struct RawRow {
            id: i64,
            path_str: String,
            name: String,
            size_i64: i64,
            is_dir_i64: i64,
            ext: Option<String>,
            added_at_ms: i64,
        }
        let raw_rows: Vec<RawRow> = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| BlackholeError::Storage("sqlite lock poisoned".to_owned()))?;
            let mut stmt = conn
                .prepare(
                    "SELECT id, path, name, size_bytes, is_dir, ext, added_at_ms
                     FROM stashed_files
                     ORDER BY added_at_ms DESC, id DESC",
                )
                .map_err(|err| BlackholeError::Storage(err.to_string()))?;

            let rows = stmt
                .query_map([], |row| {
                    Ok(RawRow {
                        id: row.get(0)?,
                        path_str: row.get(1)?,
                        name: row.get(2)?,
                        size_i64: row.get(3)?,
                        is_dir_i64: row.get(4)?,
                        ext: row.get(5)?,
                        added_at_ms: row.get(6)?,
                    })
                })
                .map_err(|err| BlackholeError::Storage(err.to_string()))?;

            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(|err| BlackholeError::Storage(err.to_string()))?);
            }
            out
        };

        let items = raw_rows
            .into_iter()
            .map(|r| {
                let path = PathBuf::from(r.path_str);
                let exists = path.exists();
                StashedFile {
                    id: r.id,
                    path,
                    name: r.name,
                    size_bytes: r.size_i64.max(0) as u64,
                    is_dir: r.is_dir_i64 != 0,
                    ext: r.ext,
                    added_at_ms: r.added_at_ms,
                    exists,
                }
            })
            .collect();
        Ok(items)
    }

    /// Alias for [`Self::list_files`] kept for Step 2.1a callers.
    pub fn list(&self) -> Result<Vec<StashedFile>, BlackholeError> {
        self.list_files()
    }

    /// Returns the total number of stashed file index entries.
    pub fn count(&self) -> Result<usize, BlackholeError> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| BlackholeError::Storage("sqlite lock poisoned".to_owned()))?;
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM stashed_files", [], |row| row.get(0))
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        Ok(count.max(0) as usize)
    }

    /// Removes a single index entry by `id`, returning `true` if a row was deleted.
    ///
    /// Never touches or deletes the original file on disk.
    pub fn remove(&self, id: i64) -> Result<bool, BlackholeError> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| BlackholeError::Storage("sqlite lock poisoned".to_owned()))?;
        let rows = conn
            .execute("DELETE FROM stashed_files WHERE id = ?1", params![id])
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        Ok(rows > 0)
    }

    /// Removes a single index entry by `id` and returns the remaining index count.
    ///
    /// Never touches or deletes the original file on disk.
    pub fn remove_file(&self, id: i64) -> Result<usize, BlackholeError> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| BlackholeError::Storage("sqlite lock poisoned".to_owned()))?;
        conn.execute("DELETE FROM stashed_files WHERE id = ?1", params![id])
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        let remaining: i64 = conn
            .query_row("SELECT COUNT(*) FROM stashed_files", [], |row| row.get(0))
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        Ok(remaining.max(0) as usize)
    }

    /// Deletes all index rows, reclaims freed pages, and truncates the WAL file.
    ///
    /// Never touches or deletes original files on disk.
    pub fn clear_all(&self) -> Result<usize, BlackholeError> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| BlackholeError::Storage("sqlite lock poisoned".to_owned()))?;
        let removed = conn
            .execute("DELETE FROM stashed_files", [])
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        reclaim_sqlite_space(&conn);
        Ok(removed)
    }

    /// Removes index rows whose target path no longer exists on disk.
    ///
    /// Probes filesystem existence outside the SQLite lock so slow drives never stall DB callers.
    pub fn prune_missing(&self) -> Result<(usize, usize), BlackholeError> {
        let candidates: Vec<(i64, String)> = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| BlackholeError::Storage("sqlite lock poisoned".to_owned()))?;
            let mut stmt = conn
                .prepare("SELECT id, path FROM stashed_files")
                .map_err(|err| BlackholeError::Storage(err.to_string()))?;
            let rows = stmt
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(|err| BlackholeError::Storage(err.to_string()))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(|err| BlackholeError::Storage(err.to_string()))?);
            }
            out
        };

        let missing_ids: Vec<i64> = candidates
            .into_iter()
            .filter_map(|(id, path_str)| (!Path::new(&path_str).exists()).then_some(id))
            .collect();

        let mut conn = self
            .conn
            .lock()
            .map_err(|_| BlackholeError::Storage("sqlite lock poisoned".to_owned()))?;
        let tx = conn
            .transaction()
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        let mut removed = 0usize;
        for id in missing_ids {
            removed += tx
                .execute("DELETE FROM stashed_files WHERE id = ?1", params![id])
                .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        }
        let remaining: i64 = tx
            .query_row("SELECT COUNT(*) FROM stashed_files", [], |row| row.get(0))
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        tx.commit()
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;

        Ok((removed, remaining.max(0) as usize))
    }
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

#[cfg(test)]
#[path = "../../../tests/blackhole/store_tests.rs"]
mod tests;
