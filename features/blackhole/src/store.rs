use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use common::sqlite::{
    SqlitePragmaOptions, apply_pragmas, reclaim_sqlite_space, reclaim_sqlite_space_if_fragmented,
};
use rusqlite::{Connection, OptionalExtension as _, params, params_from_iter};

use crate::maintenance::{count_readonly, migrate_schema};
use crate::model::{current_time_ms, deduplicate_paths_with_keys, probe_file_with_key};
use crate::{BlackholeError, IngestSummary, StashedFile};

const FREELIST_RECLAIM_THRESHOLD_PAGES: i64 = 64;

const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS stashed_files (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    path_key    TEXT NOT NULL UNIQUE,
    path        TEXT NOT NULL,
    name        TEXT NOT NULL,
    size_bytes  INTEGER NOT NULL,
    is_dir      INTEGER NOT NULL,
    ext         TEXT,
    added_at_ms INTEGER NOT NULL,
    tag         TEXT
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
        let path: PathBuf = common::default_data_dir().join("blackhole.db");
        Self::open(&path)
    }

    /// Counts stashed index rows at the default DB path read-only without mutating WAL.
    pub fn count_default_readonly() -> Result<usize, BlackholeError> {
        Self::count_readonly(&common::default_data_dir().join("blackhole.db"))
    }

    /// Counts stashed index rows at `path` in read-only mode (returns `0` if missing).
    pub fn count_readonly(path: &Path) -> Result<usize, BlackholeError> {
        count_readonly(path)
    }

    /// Creates an isolated in-memory SQLite index (primarily for unit tests).
    pub fn open_in_memory() -> Result<Self, BlackholeError> {
        let conn =
            Connection::open_in_memory().map_err(|err| BlackholeError::Storage(err.to_string()))?;
        Self::init_conn(conn)
    }

    fn init_conn(conn: Connection) -> Result<Self, BlackholeError> {
        apply_pragmas(&conn, SqlitePragmaOptions::default())
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        conn.execute_batch(SCHEMA_SQL)
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        migrate_schema(&conn)?;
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
            .prepare_cached("SELECT COALESCE(MAX(added_at_ms), 0) FROM stashed_files")
            .map_err(|err| BlackholeError::Storage(err.to_string()))?
            .query_row([], |row| row.get(0))
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        let mut ts = current_time_ms().max(max_ts.saturating_add(1));

        let mut inserted = 0usize;
        let mut updated = 0usize;
        {
            let mut exists_stmt = tx
                .prepare_cached("SELECT 1 FROM stashed_files WHERE path_key = ?1")
                .map_err(|err| BlackholeError::Storage(err.to_string()))?;
            let mut upsert_stmt = tx
                .prepare_cached(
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
                )
                .map_err(|err| BlackholeError::Storage(err.to_string()))?;

            for entry in probed {
                let is_dir_int = i64::from(entry.is_dir);
                let size_i64 = i64::try_from(entry.size_bytes).unwrap_or(i64::MAX);
                let existed = exists_stmt
                    .query_row(params![entry.path_key], |_| Ok(true))
                    .optional()
                    .map_err(|err| BlackholeError::Storage(err.to_string()))?
                    .is_some();
                upsert_stmt
                    .execute(params![
                        entry.path_key,
                        entry.path,
                        entry.name,
                        size_i64,
                        is_dir_int,
                        entry.ext,
                        ts,
                    ])
                    .map_err(|err| BlackholeError::Storage(err.to_string()))?;
                if existed {
                    updated += 1;
                } else {
                    inserted += 1;
                }
                ts = ts.saturating_add(1);
            }
        }

        let total_count: i64 = tx
            .prepare_cached("SELECT COUNT(*) FROM stashed_files")
            .map_err(|err| BlackholeError::Storage(err.to_string()))?
            .query_row([], |row| row.get(0))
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
            tag: Option<String>,
        }
        let raw_rows: Vec<RawRow> = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| BlackholeError::Storage("sqlite lock poisoned".to_owned()))?;
            let mut stmt = conn
                .prepare_cached(
                    "SELECT id, path, name, size_bytes, is_dir, ext, added_at_ms, tag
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
                        tag: row.get(7)?,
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
                let tag = r.tag.and_then(|raw| {
                    let trimmed = raw.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_owned())
                });
                StashedFile {
                    id: r.id,
                    path,
                    name: r.name,
                    tag,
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

    /// Updates or clears the custom display `tag` for entry `id`.
    ///
    /// Trims surrounding whitespace; blank input clears the tag back to `None`.
    pub fn set_item_tag(&self, id: i64, tag: Option<String>) -> Result<bool, BlackholeError> {
        let normalized = tag.and_then(|raw| {
            let trimmed = raw.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        });
        let conn = self
            .conn
            .lock()
            .map_err(|_| BlackholeError::Storage("sqlite lock poisoned".to_owned()))?;
        let rows = conn
            .prepare_cached("UPDATE stashed_files SET tag = ?1 WHERE id = ?2")
            .map_err(|err| BlackholeError::Storage(err.to_string()))?
            .execute(params![normalized, id])
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        Ok(rows > 0)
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
            .prepare_cached("SELECT COUNT(*) FROM stashed_files")
            .map_err(|err| BlackholeError::Storage(err.to_string()))?
            .query_row([], |row| row.get(0))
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
            .prepare_cached("DELETE FROM stashed_files WHERE id = ?1")
            .map_err(|err| BlackholeError::Storage(err.to_string()))?
            .execute(params![id])
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        if rows > 0 {
            reclaim_sqlite_space_if_fragmented(&conn, FREELIST_RECLAIM_THRESHOLD_PAGES);
        }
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
        let rows = conn
            .prepare_cached("DELETE FROM stashed_files WHERE id = ?1")
            .map_err(|err| BlackholeError::Storage(err.to_string()))?
            .execute(params![id])
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        if rows > 0 {
            reclaim_sqlite_space_if_fragmented(&conn, FREELIST_RECLAIM_THRESHOLD_PAGES);
        }
        let remaining: i64 = conn
            .prepare_cached("SELECT COUNT(*) FROM stashed_files")
            .map_err(|err| BlackholeError::Storage(err.to_string()))?
            .query_row([], |row| row.get(0))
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
        reclaim_sqlite_space(&conn, true);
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
                .prepare_cached("SELECT id, path FROM stashed_files")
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

        if missing_ids.is_empty() {
            return Ok((0, self.count()?));
        }

        let mut conn = self
            .conn
            .lock()
            .map_err(|_| BlackholeError::Storage("sqlite lock poisoned".to_owned()))?;
        let tx = conn
            .transaction()
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        let mut removed = 0usize;
        const CHUNK_SIZE: usize = 100;
        for chunk in missing_ids.chunks(CHUNK_SIZE) {
            if chunk.len() == 1 {
                removed += tx
                    .prepare_cached("DELETE FROM stashed_files WHERE id = ?1")
                    .map_err(|err| BlackholeError::Storage(err.to_string()))?
                    .execute(params![chunk[0]])
                    .map_err(|err| BlackholeError::Storage(err.to_string()))?;
            } else {
                let placeholders = vec!["?"; chunk.len()].join(", ");
                let sql = format!("DELETE FROM stashed_files WHERE id IN ({placeholders})");
                removed += tx
                    .execute(&sql, params_from_iter(chunk.iter()))
                    .map_err(|err| BlackholeError::Storage(err.to_string()))?;
            }
        }
        let remaining: i64 = tx
            .prepare_cached("SELECT COUNT(*) FROM stashed_files")
            .map_err(|err| BlackholeError::Storage(err.to_string()))?
            .query_row([], |row| row.get(0))
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        tx.commit()
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
        if removed > 0 {
            reclaim_sqlite_space_if_fragmented(&conn, FREELIST_RECLAIM_THRESHOLD_PAGES);
        }

        Ok((removed, remaining.max(0) as usize))
    }
}

#[cfg(test)]
#[path = "../../../tests/blackhole/store_tests.rs"]
mod tests;
