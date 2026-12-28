use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use plugins_db::PluginsDb;
use rusqlite::{OptionalExtension as _, Row, params, params_from_iter};

use crate::{
    StickerError, StickerItem, StickerSource, is_supported_image_path,
    read_image_dimensions_from_path, read_png_dimensions,
};

const FREELIST_RECLAIM_THRESHOLD_PAGES: i64 = 64;

const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS sticker_board_items (
    id         TEXT PRIMARY KEY,
    path_key   TEXT NOT NULL UNIQUE,
    path       TEXT NOT NULL,
    width      INTEGER NOT NULL,
    height     INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    sort_order INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_sticker_board_order
    ON sticker_board_items (sort_order DESC);
";

/// Maximum number of in-memory clipboard screenshots retained in RAM.
const MAX_MEMORY_STICKERS: usize = 32;
/// Maximum total RAM budget for in-memory clipboard PNG screenshots (64 MiB).
const MAX_MEMORY_STICKER_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone)]
struct MemoryEntry {
    order: i64,
    content_hash: u64,
    item: StickerItem,
}

#[derive(Debug, Default)]
struct MemoryState {
    items: Vec<MemoryEntry>,
    total_bytes: usize,
    next_order: i64,
    next_seq: u64,
}

/// Thread-safe, cheaply cloneable Sticker Board service.
///
/// Local image path indices are stored in the `sticker_board_items` table of the shared
/// `plugins.db` database without copying files. Clipboard PNG screenshots (`MemoryPng`) are kept
/// strictly in memory and are never persisted to disk.
#[derive(Clone, Debug)]
pub struct StickerBoardService {
    db: PluginsDb,
    memory: Arc<Mutex<MemoryState>>,
}

impl StickerBoardService {
    /// Initializes the `sticker_board_items` table on a shared [`PluginsDb`].
    ///
    /// Deliberately avoids synchronous filesystem `is_file()` checks or destructive pruning on
    /// startup so app launch stays fast and images on offline removable/network drives are never
    /// permanently lost. Call [`Self::prune_missing`] explicitly when cleanup is desired.
    pub fn open_shared(db: PluginsDb) -> Result<Self, StickerError> {
        let max_order: i64 = db.with_conn(|conn| {
            conn.execute_batch(SCHEMA_SQL)?;
            let max_val: i64 = conn
                .prepare_cached("SELECT COALESCE(MAX(sort_order), 0) FROM sticker_board_items")?
                .query_row([], |row| row.get(0))?;
            Ok::<_, StickerError>(max_val)
        })?;

        Ok(Self {
            db,
            memory: Arc::new(Mutex::new(MemoryState {
                items: Vec::new(),
                total_bytes: 0,
                next_order: max_order.saturating_add(1),
                next_seq: 1,
            })),
        })
    }

    /// Removes indexed file-path entries whose target files no longer exist or are unsupported.
    ///
    /// Probes filesystem existence outside the SQLite lock and batch-deletes missing rows inside
    /// a single transaction. Never touches original files on disk.
    pub fn prune_missing(&self) -> Result<usize, StickerError> {
        let candidates: Vec<(String, String)> = self.db.with_conn(|conn| {
            let mut stmt = conn.prepare_cached("SELECT id, path FROM sticker_board_items")?;
            let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok::<_, StickerError>(out)
        })?;

        let invalid_ids: Vec<String> = candidates
            .into_iter()
            .filter_map(|(id, raw_path)| {
                let path = Path::new(&raw_path);
                (!path.is_file() || !is_supported_image_path(path)).then_some(id)
            })
            .collect();

        if invalid_ids.is_empty() {
            return Ok(0);
        }

        let removed = self.db.with_conn_mut(|conn| {
            let tx = conn.transaction()?;
            let mut count = 0usize;
            const CHUNK_SIZE: usize = 100;
            for chunk in invalid_ids.chunks(CHUNK_SIZE) {
                if chunk.len() == 1 {
                    count += tx
                        .prepare_cached("DELETE FROM sticker_board_items WHERE id = ?1")?
                        .execute(params![&chunk[0]])?;
                } else {
                    let placeholders = vec!["?"; chunk.len()].join(", ");
                    let sql =
                        format!("DELETE FROM sticker_board_items WHERE id IN ({placeholders})");
                    count += tx.execute(&sql, params_from_iter(chunk.iter()))?;
                }
            }
            tx.commit()?;
            Ok::<_, StickerError>(count)
        })?;
        if removed > 0 {
            let _ = self
                .db
                .incremental_vacuum_if_fragmented(FREELIST_RECLAIM_THRESHOLD_PAGES);
        }
        Ok(removed)
    }

    /// Opens the default `%LOCALAPPDATA%/WinNotch/plugins.db` and initializes `sticker_board_items`.
    pub fn open_default() -> Result<Self, StickerError> {
        Self::open_shared(PluginsDb::open_default()?)
    }

    /// Opens an isolated SQLite database at `path` (useful for tests or standalone usage).
    pub fn open(path: &Path) -> Result<Self, StickerError> {
        Self::open_shared(PluginsDb::open(path)?)
    }

    /// Creates an isolated in-memory database (primarily for unit tests).
    pub fn open_in_memory() -> Result<Self, StickerError> {
        Self::open_shared(PluginsDb::open_in_memory()?)
    }

    /// Returns all sticker items (persisted paths + in-memory screenshots) ordered newest-first.
    pub fn list(&self) -> Result<Vec<StickerItem>, StickerError> {
        let mut combined: Vec<(i64, StickerItem)> = self.db.with_conn(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT id, path, width, height, created_at, sort_order
                 FROM sticker_board_items
                 ORDER BY sort_order DESC",
            )?;
            let rows = stmt.query_map([], row_to_item)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok::<_, StickerError>(out)
        })?;

        {
            let guard = self.lock_memory()?;
            combined.extend(
                guard
                    .items
                    .iter()
                    .map(|entry| (entry.order, entry.item.clone())),
            );
        }

        combined.sort_by_key(|a| std::cmp::Reverse(a.0));
        Ok(combined.into_iter().map(|(_, item)| item).collect())
    }

    /// Returns a cloned item by `id`, if present.
    pub fn get(&self, id: &str) -> Result<Option<StickerItem>, StickerError> {
        {
            let guard = self.lock_memory()?;
            if let Some(entry) = guard.items.iter().find(|entry| entry.item.id == id) {
                return Ok(Some(entry.item.clone()));
            }
        }
        self.db.with_conn(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT id, path, width, height, created_at, sort_order
                 FROM sticker_board_items
                 WHERE id = ?1",
            )?;
            let found = stmt
                .query_row(params![id], row_to_item)
                .optional()?
                .map(|(_, item)| item);
            Ok(found)
        })
    }

    /// Validates, deduplicates, and indexes a local image path in place without copying the file.
    ///
    /// Returns `Ok(None)` when the path is already indexed.
    pub fn add_from_file(&self, path: &Path) -> Result<Option<StickerItem>, StickerError> {
        if !path.is_file() {
            return Err(StickerError::Image(
                "path is not a readable file".to_owned(),
            ));
        }
        if !is_supported_image_path(path) {
            return Err(StickerError::UnsupportedFormat);
        }

        let normalized = normalize_path(path);
        let dedup_key = common::normalize_path_key_lexical(&normalized);
        let (width, height) = read_image_dimensions_from_path(&normalized)?;
        let now_ms = current_unix_millis();
        let created_at = now_ms / 1_000;

        let (sort_order, seq) = {
            let mut guard = self.lock_memory()?;
            let order = guard.next_order;
            let seq = guard.next_seq;
            guard.next_order = guard.next_order.saturating_add(1);
            guard.next_seq = guard.next_seq.saturating_add(1);
            (order, seq)
        };

        let id = format!("st-f-{now_ms}-{seq}");
        let path_str = normalized.to_string_lossy().into_owned();
        let inserted = self.db.with_conn_mut(|conn| {
            let tx = conn.transaction()?;
            let exists: bool = tx
                .prepare_cached("SELECT 1 FROM sticker_board_items WHERE path_key = ?1")?
                .query_row(params![dedup_key], |_| Ok(true))
                .optional()?
                .unwrap_or(false);
            if exists {
                return Ok::<_, StickerError>(false);
            }
            let db_max: i64 = tx
                .prepare_cached("SELECT COALESCE(MAX(sort_order), 0) FROM sticker_board_items")?
                .query_row([], |row| row.get(0))?;
            let effective_order = sort_order.max(db_max.saturating_add(1));
            tx.prepare_cached(
                "INSERT INTO sticker_board_items
                    (id, path_key, path, width, height, created_at, sort_order)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?
            .execute(params![
                id,
                dedup_key,
                path_str,
                i64::from(width),
                i64::from(height),
                created_at as i64,
                effective_order,
            ])?;
            tx.commit()?;
            Ok(true)
        })?;

        if !inserted {
            return Ok(None);
        }

        Ok(Some(StickerItem {
            id,
            source: StickerSource::FilePath(normalized),
            width,
            height,
            created_at,
        }))
    }

    /// Adds a clipboard PNG screenshot strictly in memory (never written to SQLite or disk).
    ///
    /// Deduplicates identical PNG payloads by content hash + byte equality (bumping the existing
    /// entry to the top without allocating a duplicate copy) and evicts the oldest in-memory
    /// screenshots when exceeding [`MAX_MEMORY_STICKERS`] or [`MAX_MEMORY_STICKER_BYTES`].
    pub fn add_from_clipboard_png(
        &self,
        bytes: Vec<u8>,
    ) -> Result<Option<StickerItem>, StickerError> {
        if bytes.is_empty() {
            return Ok(None);
        }
        if bytes.len() > MAX_MEMORY_STICKER_BYTES {
            return Err(StickerError::Image(
                "clipboard screenshot exceeds memory budget".to_owned(),
            ));
        }
        let (width, height) = read_png_dimensions(&bytes)?;
        let content_hash = hash_bytes(&bytes);
        let now_ms = current_unix_millis();
        let added_bytes = bytes.len();
        let mut guard = self.lock_memory()?;

        if let Some(pos) = guard.items.iter().position(|entry| {
            entry.content_hash == content_hash
                && matches!(
                    &entry.item.source,
                    StickerSource::MemoryPng(existing) if existing.as_slice() == bytes.as_slice()
                )
        }) {
            let mut existing = guard.items.remove(pos);
            let order = guard.next_order;
            guard.next_order = guard.next_order.saturating_add(1);
            existing.order = order;
            let item = existing.item.clone();
            guard.items.push(existing);
            return Ok(Some(item));
        }

        let order = guard.next_order;
        let seq = guard.next_seq;
        guard.next_order = guard.next_order.saturating_add(1);
        guard.next_seq = guard.next_seq.saturating_add(1);
        let item = StickerItem {
            id: format!("st-m-{now_ms}-{seq}"),
            source: StickerSource::MemoryPng(Arc::new(bytes)),
            width,
            height,
            created_at: now_ms / 1_000,
        };
        guard.items.push(MemoryEntry {
            order,
            content_hash,
            item: item.clone(),
        });
        guard.total_bytes = guard.total_bytes.saturating_add(added_bytes);
        while guard.items.len() > 1
            && (guard.items.len() > MAX_MEMORY_STICKERS
                || guard.total_bytes > MAX_MEMORY_STICKER_BYTES)
        {
            let evicted = guard.items.remove(0);
            if let StickerSource::MemoryPng(data) = evicted.item.source {
                guard.total_bytes = guard.total_bytes.saturating_sub(data.len());
            }
        }
        Ok(Some(item))
    }

    /// Removes only the index entry for `id` (never deletes any original local image file).
    pub fn delete(&self, id: &str) -> Result<bool, StickerError> {
        {
            let mut guard = self.lock_memory()?;
            if let Some(idx) = guard.items.iter().position(|entry| entry.item.id == id) {
                let removed = guard.items.remove(idx);
                if let StickerSource::MemoryPng(data) = removed.item.source {
                    guard.total_bytes = guard.total_bytes.saturating_sub(data.len());
                }
                return Ok(true);
            }
        }
        let deleted = self.db.with_conn(|conn| {
            let changed = conn
                .prepare_cached("DELETE FROM sticker_board_items WHERE id = ?1")?
                .execute(params![id])?;
            Ok::<_, StickerError>(changed > 0)
        })?;
        if deleted {
            let _ = self
                .db
                .incremental_vacuum_if_fragmented(FREELIST_RECLAIM_THRESHOLD_PAGES);
        }
        Ok(deleted)
    }

    /// Clears all sticker index records and in-memory screenshots (never deletes local image files).
    pub fn clear(&self) -> Result<usize, StickerError> {
        let mem_removed = {
            let mut guard = self.lock_memory()?;
            let count = guard.items.len();
            guard.items.clear();
            guard.total_bytes = 0;
            count
        };
        let db_removed = self.db.with_conn(|conn| {
            let changed = conn.execute("DELETE FROM sticker_board_items", [])?;
            Ok::<_, StickerError>(changed)
        })?;
        let _ = self.db.incremental_vacuum();
        Ok(mem_removed + db_removed)
    }

    /// Returns `(total_count, logical_bytes)` across persisted path indices and in-memory PNGs.
    pub fn usage(&self) -> Result<(usize, u64), StickerError> {
        let (db_count, db_bytes): (i64, i64) = self.db.with_conn(|conn| {
            let pair = conn
                .prepare_cached(
                    "SELECT COUNT(*),
                            COALESCE(SUM(
                                LENGTH(CAST(id AS BLOB)) +
                                LENGTH(CAST(path_key AS BLOB)) +
                                LENGTH(CAST(path AS BLOB)) +
                                32
                            ), 0)
                     FROM sticker_board_items",
                )?
                .query_row([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            Ok::<_, StickerError>(pair)
        })?;

        let (mem_count, mem_bytes) = {
            let guard = self.lock_memory()?;
            let count = guard.items.len();
            let bytes: u64 = guard
                .items
                .iter()
                .map(|entry| match &entry.item.source {
                    StickerSource::MemoryPng(data) => data.len() as u64,
                    StickerSource::FilePath(_) => 0,
                })
                .sum();
            (count, bytes)
        };

        Ok((
            (db_count.max(0) as usize).saturating_add(mem_count),
            (db_bytes.max(0) as u64).saturating_add(mem_bytes),
        ))
    }

    fn lock_memory(&self) -> Result<std::sync::MutexGuard<'_, MemoryState>, StickerError> {
        self.memory.lock().map_err(|_| StickerError::LockPoisoned)
    }
}

fn row_to_item(row: &Row<'_>) -> rusqlite::Result<(i64, StickerItem)> {
    let id: String = row.get(0)?;
    let path_str: String = row.get(1)?;
    let width_i64: i64 = row.get(2)?;
    let height_i64: i64 = row.get(3)?;
    let created_at_i64: i64 = row.get(4)?;
    let sort_order: i64 = row.get(5)?;
    Ok((
        sort_order,
        StickerItem {
            id,
            source: StickerSource::FilePath(PathBuf::from(path_str)),
            width: u32::try_from(width_i64).unwrap_or(0),
            height: u32::try_from(height_i64).unwrap_or(0),
            created_at: created_at_i64.max(0) as u64,
        },
    ))
}

fn normalize_path(path: &Path) -> PathBuf {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    PathBuf::from(common::strip_verbatim_prefix(&resolved.to_string_lossy()))
}

fn current_unix_millis() -> u64 {
    common::current_time_ms().max(0) as u64
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}
