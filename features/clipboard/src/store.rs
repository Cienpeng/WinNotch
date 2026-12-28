use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::sqlite::{
    SqlitePragmaOptions, apply_pragmas, count_table_readonly, reclaim_sqlite_space,
    reclaim_sqlite_space_if_fragmented,
};
use rusqlite::{Connection, OptionalExtension as _, params, types::Value};

use crate::classifier::classify_text;
use crate::hash::hash_with_domain;
use crate::model::current_time_ms;
use crate::store_sql::{
    PreparedItem, SCHEMA_SQL, SUMMARY_TEXT_MAX_CHARS, delete_ids_in_tx, escape_like_pattern,
    migrate_schema, normalize_source_app, prune_excess_in_tx, query_unpinned_image_paths,
    remove_orphan_files, row_to_item, upsert_in_tx,
};
use crate::{ClipboardError, ClipboardItem, ClipboardQuery, ContentKind, NewClipboardItem};

/// Default history capacity cap; oldest **unpinned** entries beyond this cap are pruned.
pub const DEFAULT_MAX_HISTORY_ITEMS: usize = 100;
/// Default total disk budget for cached clipboard PNG screenshots (100 MiB).
pub const DEFAULT_MAX_IMAGE_CACHE_BYTES: u64 = 100 * 1024 * 1024;

const FREELIST_RECLAIM_THRESHOLD_PAGES: i64 = 64;

/// RAII guard preventing `cleanup_orphan_images` from deleting a newly written PNG before commit.
struct InFlightImageGuard {
    map: Arc<Mutex<HashMap<PathBuf, usize>>>,
    path: PathBuf,
}

impl InFlightImageGuard {
    fn acquire(map: &Arc<Mutex<HashMap<PathBuf, usize>>>, path: PathBuf) -> Self {
        let mut guard = map.lock().unwrap_or_else(|poison| poison.into_inner());
        *guard.entry(path.clone()).or_insert(0) += 1;
        Self {
            map: Arc::clone(map),
            path,
        }
    }
}

impl Drop for InFlightImageGuard {
    fn drop(&mut self) {
        let mut guard = self.map.lock().unwrap_or_else(|poison| poison.into_inner());
        if let Some(count) = guard.get_mut(&self.path) {
            if *count <= 1 {
                guard.remove(&self.path);
            } else {
                *count -= 1;
            }
        }
    }
}

/// Thread-safe semantic clipboard history store backed by SQLite FTS5 (`trigram`) and disk PNG cache.
#[derive(Clone)]
pub struct ClipboardService {
    conn: Arc<Mutex<Connection>>,
    images_dir: PathBuf,
    max_items: Arc<AtomicUsize>,
    max_image_cache_bytes: Arc<AtomicU64>,
    in_flight_images: Arc<Mutex<HashMap<PathBuf, usize>>>,
}

impl ClipboardService {
    /// Opens or initializes the clipboard SQLite database and PNG cache directory.
    pub fn open(db_path: &Path, images_dir: &Path) -> Result<Self, ClipboardError> {
        Self::open_with_limits(
            db_path,
            images_dir,
            DEFAULT_MAX_HISTORY_ITEMS,
            DEFAULT_MAX_IMAGE_CACHE_BYTES,
        )
    }

    /// Opens the store with a custom maximum item capacity (primarily for tests).
    pub fn open_with_capacity(
        db_path: &Path,
        images_dir: &Path,
        max_items: usize,
    ) -> Result<Self, ClipboardError> {
        Self::open_with_limits(
            db_path,
            images_dir,
            max_items,
            DEFAULT_MAX_IMAGE_CACHE_BYTES,
        )
    }

    /// Opens the store with custom item count and PNG disk budget limits.
    pub fn open_with_limits(
        db_path: &Path,
        images_dir: &Path,
        max_items: usize,
        max_image_cache_bytes: u64,
    ) -> Result<Self, ClipboardError> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| ClipboardError::Io(err.to_string()))?;
        }
        std::fs::create_dir_all(images_dir).map_err(|err| ClipboardError::Io(err.to_string()))?;
        let conn =
            Connection::open(db_path).map_err(|err| ClipboardError::Storage(err.to_string()))?;
        Self::init_conn(
            conn,
            images_dir.to_path_buf(),
            max_items.max(1),
            max_image_cache_bytes.max(1),
        )
    }

    /// Opens the per-user store at `%LOCALAPPDATA%/WinNotch/clipboard.db` + `clipboard_images/`.
    pub fn open_default() -> Result<Self, ClipboardError> {
        Self::open_default_with_limits(DEFAULT_MAX_HISTORY_ITEMS, DEFAULT_MAX_IMAGE_CACHE_BYTES)
    }

    /// Opens the per-user store with the caller's configured item count and PNG disk budget.
    pub fn open_default_with_limits(
        max_items: usize,
        max_image_cache_bytes: u64,
    ) -> Result<Self, ClipboardError> {
        let root = common::default_data_dir();
        Self::open_with_limits(
            &root.join("clipboard.db"),
            &root.join("clipboard_images"),
            max_items,
            max_image_cache_bytes,
        )
    }

    /// Counts stored clipboard rows at the default DB path read-only without mutating WAL.
    pub fn count_default_readonly() -> Result<usize, ClipboardError> {
        Self::count_readonly(&common::default_data_dir().join("clipboard.db"))
    }

    /// Counts stored clipboard rows at `db_path` in read-only mode (returns `0` if missing).
    pub fn count_readonly(db_path: &Path) -> Result<usize, ClipboardError> {
        Ok(count_table_readonly(db_path, "clipboard_items").unwrap_or(0))
    }

    /// Creates an isolated in-memory store paired with a directory for image cache files (tests).
    pub fn open_in_memory(images_dir: &Path) -> Result<Self, ClipboardError> {
        Self::open_in_memory_with_capacity(images_dir, DEFAULT_MAX_HISTORY_ITEMS)
    }

    /// Creates an isolated in-memory store with a custom capacity cap (tests).
    pub fn open_in_memory_with_capacity(
        images_dir: &Path,
        max_items: usize,
    ) -> Result<Self, ClipboardError> {
        std::fs::create_dir_all(images_dir).map_err(|err| ClipboardError::Io(err.to_string()))?;
        let conn =
            Connection::open_in_memory().map_err(|err| ClipboardError::Storage(err.to_string()))?;
        Self::init_conn(
            conn,
            images_dir.to_path_buf(),
            max_items.max(1),
            DEFAULT_MAX_IMAGE_CACHE_BYTES,
        )
    }

    fn init_conn(
        mut conn: Connection,
        images_dir: PathBuf,
        max_items: usize,
        max_image_cache_bytes: u64,
    ) -> Result<Self, ClipboardError> {
        apply_pragmas(&conn, SqlitePragmaOptions::fts_heavy())
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        conn.execute_batch(SCHEMA_SQL)
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        migrate_schema(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            images_dir,
            max_items: Arc::new(AtomicUsize::new(max_items.max(1))),
            max_image_cache_bytes: Arc::new(AtomicU64::new(max_image_cache_bytes.max(1))),
            in_flight_images: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// Updates the retention limits and immediately prunes oldest unpinned entries exceeding them.
    pub fn set_limits(
        &self,
        max_items: usize,
        max_image_cache_bytes: u64,
    ) -> Result<usize, ClipboardError> {
        let clamped_items = max_items.max(1);
        let clamped_bytes = max_image_cache_bytes.max(1);
        self.max_items.store(clamped_items, Ordering::Relaxed);
        self.max_image_cache_bytes
            .store(clamped_bytes, Ordering::Relaxed);

        let mut conn = self
            .conn
            .lock()
            .map_err(|_| ClipboardError::Storage("sqlite lock poisoned".to_owned()))?;
        let tx = conn
            .transaction()
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        let excess = prune_excess_in_tx(&tx, clamped_items, None)?;
        let image_orphans = prune_image_budget_in_tx(&tx, clamped_bytes, None)?;
        let pruned_count = excess.deleted_rows.saturating_add(image_orphans.len());
        let mut orphan_paths = excess.orphan_image_paths;
        orphan_paths.extend(image_orphans);
        tx.commit()
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        if pruned_count > 0 {
            reclaim_sqlite_space(&conn, true);
        }
        drop(conn);

        if !orphan_paths.is_empty() {
            remove_orphan_files(&orphan_paths);
        }
        Ok(pruned_count)
    }

    /// Classifies, deduplicates, persists, and bumps a newly captured clipboard item to top.
    pub fn upsert(&self, item: NewClipboardItem) -> Result<ClipboardItem, ClipboardError> {
        let (prepared, newly_written_png, _in_flight_guard) = self.prepare_item(item)?;
        let res: Result<(ClipboardItem, Vec<PathBuf>), ClipboardError> = (|| {
            let mut conn = self
                .conn
                .lock()
                .map_err(|_| ClipboardError::Storage("sqlite lock poisoned".to_owned()))?;
            let tx = conn
                .transaction()
                .map_err(|err| ClipboardError::Storage(err.to_string()))?;

            let max_ts: i64 = tx
                .prepare_cached("SELECT COALESCE(MAX(updated_at_ms), 0) FROM clipboard_items")
                .map_err(|err| ClipboardError::Storage(err.to_string()))?
                .query_row([], |row| row.get(0))
                .map_err(|err| ClipboardError::Storage(err.to_string()))?;
            let ts = current_time_ms().max(max_ts.saturating_add(1));

            let max_items = self.max_items.load(Ordering::Relaxed);
            let max_image_bytes = self.max_image_cache_bytes.load(Ordering::Relaxed);
            let upserted = upsert_in_tx(&tx, &prepared, ts)?;
            let excess = prune_excess_in_tx(&tx, max_items, Some(upserted.id))?;
            let mut total_pruned = excess.deleted_rows;
            let mut orphan_paths = excess.orphan_image_paths;
            if prepared.kind == ContentKind::Image {
                let image_orphans =
                    prune_image_budget_in_tx(&tx, max_image_bytes, Some(upserted.id))?;
                total_pruned = total_pruned.saturating_add(image_orphans.len());
                orphan_paths.extend(image_orphans);
            }
            tx.commit()
                .map_err(|err| ClipboardError::Storage(err.to_string()))?;
            if total_pruned > 0 {
                reclaim_sqlite_space_if_fragmented(&conn, FREELIST_RECLAIM_THRESHOLD_PAGES);
            }
            let text_char_count = prepared
                .text_content
                .as_deref()
                .map(|text| text.chars().count());
            let saved = ClipboardItem {
                id: upserted.id,
                kind: prepared.kind,
                text_content: prepared.text_content,
                text_char_count,
                is_text_truncated: false,
                image_path: upserted.image_path.map(PathBuf::from),
                image_width: upserted.image_width.and_then(|v| u32::try_from(v).ok()),
                image_height: upserted.image_height.and_then(|v| u32::try_from(v).ok()),
                color_rgba: prepared.color_rgba,
                content_hash: prepared.content_hash,
                source_app: upserted.source_app,
                pinned: upserted.pinned,
                updated_at_ms: ts,
            };
            Ok((saved, orphan_paths))
        })();

        match res {
            Ok((saved, orphan_paths)) => {
                drop(_in_flight_guard);
                remove_orphan_files(&orphan_paths);
                Ok(saved)
            }
            Err(err) => {
                if let Some(path) = newly_written_png {
                    let is_referenced = self
                        .conn
                        .lock()
                        .ok()
                        .and_then(|conn| {
                            conn.prepare_cached(
                                "SELECT 1 FROM clipboard_items WHERE image_path = ?1 LIMIT 1",
                            )
                            .ok()?
                            .query_row(params![path.to_string_lossy()], |_| Ok(true))
                            .optional()
                            .ok()
                            .flatten()
                        })
                        .unwrap_or(false);
                    if !is_referenced {
                        remove_orphan_files(&[path]);
                    }
                }
                drop(_in_flight_guard);
                Err(err)
            }
        }
    }

    /// Searches clipboard history ordered by `pinned DESC, updated_at_ms DESC`.
    ///
    /// Uses FTS5 (`trigram`) when all query tokens have >= 3 characters and automatically falls
    /// back to escaped `LIKE` when any token has 1–2 characters (supporting CJK single chars).
    pub fn search(&self, query: &ClipboardQuery) -> Result<Vec<ClipboardItem>, ClipboardError> {
        self.search_inner(query, false)
    }

    /// Searches clipboard history returning lightweight summary projections (`SUBSTR` up to 512
    /// chars + exact `LENGTH(text_content)` char count) so large text entries stay out of RAM
    /// until requested via [`Self::get_text`].
    pub fn search_summaries(
        &self,
        query: &ClipboardQuery,
    ) -> Result<Vec<ClipboardItem>, ClipboardError> {
        self.search_inner(query, true)
    }

    /// Loads the full untruncated `text_content` of a single clipboard entry by `id`.
    pub fn get_text(&self, id: i64) -> Result<Option<String>, ClipboardError> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ClipboardError::Storage("sqlite lock poisoned".to_owned()))?;
        let text: Option<Option<String>> = conn
            .prepare_cached("SELECT text_content FROM clipboard_items WHERE id = ?1")
            .map_err(|err| ClipboardError::Storage(err.to_string()))?
            .query_row(params![id], |row| row.get(0))
            .optional()
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        Ok(text.flatten())
    }

    fn search_inner(
        &self,
        query: &ClipboardQuery,
        summary_only: bool,
    ) -> Result<Vec<ClipboardItem>, ClipboardError> {
        let limit = i64::try_from(query.limit.clamp(1, 500)).unwrap_or(500);
        let tokens: Vec<String> = query
            .keyword
            .split_whitespace()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();

        let conn = self
            .conn
            .lock()
            .map_err(|_| ClipboardError::Storage("sqlite lock poisoned".to_owned()))?;

        let mut sql = if summary_only {
            format!(
                "SELECT c.id, c.kind, SUBSTR(c.text_content, 1, {SUMMARY_TEXT_MAX_CHARS}),
                        c.image_path, c.image_width, c.image_height,
                        c.color_rgba, c.content_hash, c.source_app, c.pinned, c.updated_at_ms,
                        LENGTH(c.text_content)
                 FROM clipboard_items c"
            )
        } else {
            String::from(
                "SELECT c.id, c.kind, c.text_content, c.image_path, c.image_width, c.image_height,
                        c.color_rgba, c.content_hash, c.source_app, c.pinned, c.updated_at_ms,
                        LENGTH(c.text_content)
                 FROM clipboard_items c",
            )
        };
        let mut clauses: Vec<String> = Vec::new();
        let mut values: Vec<Value> = Vec::new();

        if !tokens.is_empty() {
            let use_fts = tokens.iter().all(|tok| tok.chars().count() >= 3);
            if use_fts {
                sql.push_str(" JOIN clipboard_fts f ON f.rowid = c.id");
                let fts_expr = tokens
                    .iter()
                    .map(|tok| format!("\"{}\"", tok.replace('"', "\"\"")))
                    .collect::<Vec<_>>()
                    .join(" AND ");
                values.push(Value::Text(fts_expr));
                clauses.push(format!("clipboard_fts MATCH ?{}", values.len()));
            } else {
                for tok in &tokens {
                    let pattern = format!("%{}%", escape_like_pattern(tok));
                    values.push(Value::Text(pattern));
                    let idx = values.len();
                    clauses.push(format!(
                        "(LOWER(COALESCE(c.text_content, '')) LIKE LOWER(?{idx}) ESCAPE '\\' \
                         OR LOWER(COALESCE(c.source_app, '')) LIKE LOWER(?{idx}) ESCAPE '\\')"
                    ));
                }
            }
        }

        if let Some(kind) = query.kind_filter {
            values.push(Value::Text(kind.as_str().to_owned()));
            clauses.push(format!("c.kind = ?{}", values.len()));
        }
        if query.pinned_only {
            clauses.push("c.pinned = 1".to_owned());
        }
        if !clauses.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&clauses.join(" AND "));
        }
        values.push(Value::Integer(limit));
        sql.push_str(&format!(
            " ORDER BY c.pinned DESC, c.updated_at_ms DESC, c.id DESC LIMIT ?{}",
            values.len()
        ));

        let mut stmt = conn
            .prepare_cached(&sql)
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(values.iter()), |row| {
                row_to_item(row, summary_only)
            })
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;

        let mut items = Vec::new();
        for row in rows {
            items.push(row.map_err(|err| ClipboardError::Storage(err.to_string()))?);
        }
        Ok(items)
    }

    /// Returns the total number of stored clipboard entries without loading row payloads.
    pub fn count(&self) -> Result<usize, ClipboardError> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ClipboardError::Storage("sqlite lock poisoned".to_owned()))?;
        let count: i64 = conn
            .prepare_cached("SELECT COUNT(*) FROM clipboard_items")
            .map_err(|err| ClipboardError::Storage(err.to_string()))?
            .query_row([], |row| row.get(0))
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        Ok(usize::try_from(count.max(0)).unwrap_or(0))
    }

    /// Toggles `pinned` on the given record in a single SQL statement and returns its new state.
    pub fn toggle_pin(&self, id: i64) -> Result<bool, ClipboardError> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ClipboardError::Storage("sqlite lock poisoned".to_owned()))?;
        let mut stmt = conn
            .prepare_cached(
                "UPDATE clipboard_items SET pinned = CASE WHEN pinned = 0 THEN 1 ELSE 0 END WHERE id = ?1 RETURNING pinned",
            )
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        let pinned_i64: i64 =
            stmt.query_row(params![id], |row| row.get(0))
                .map_err(|err| match err {
                    rusqlite::Error::QueryReturnedNoRows => {
                        ClipboardError::InvalidInput(format!("clipboard item {id} not found"))
                    }
                    other => ClipboardError::Storage(other.to_string()),
                })?;
        Ok(pinned_i64 != 0)
    }

    /// Deletes a single entry and removes its cached PNG file (`content_hash` is unique per row).
    pub fn delete(&self, id: i64) -> Result<bool, ClipboardError> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| ClipboardError::Storage("sqlite lock poisoned".to_owned()))?;
        let tx = conn
            .transaction()
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;

        let image_path: Option<Option<String>> = tx
            .prepare_cached("DELETE FROM clipboard_items WHERE id = ?1 RETURNING image_path")
            .map_err(|err| ClipboardError::Storage(err.to_string()))?
            .query_row(params![id], |row| row.get(0))
            .optional()
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        tx.commit()
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        if image_path.is_some() {
            reclaim_sqlite_space_if_fragmented(&conn, FREELIST_RECLAIM_THRESHOLD_PAGES);
        }
        drop(conn);

        if let Some(Some(ref path)) = image_path {
            remove_orphan_files(&[PathBuf::from(path)]);
        }
        Ok(image_path.is_some())
    }

    /// Deletes all unpinned entries, prunes cached PNG files on disk, and reclaims free pages.
    pub fn clear_unpinned(&self) -> Result<usize, ClipboardError> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| ClipboardError::Storage("sqlite lock poisoned".to_owned()))?;
        let tx = conn
            .transaction()
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;

        let orphan_paths: Vec<PathBuf> = query_unpinned_image_paths(&tx)?
            .into_iter()
            .map(PathBuf::from)
            .collect();
        let removed = tx
            .execute("DELETE FROM clipboard_items WHERE pinned = 0", [])
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        tx.commit()
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        reclaim_sqlite_space(&conn, true);
        drop(conn);

        remove_orphan_files(&orphan_paths);
        Ok(removed)
    }

    /// Removes PNG files inside `images_dir` that are no longer referenced by any row
    /// or currently being written by an in-flight `upsert`.
    pub fn cleanup_orphan_images(&self) -> Result<usize, ClipboardError> {
        // Scan disk BEFORE acquiring DB/in-flight locks so any concurrent upsert started before
        // this scan is guaranteed to appear in either `referenced` (committed) or `in_flight_images`.
        let Ok(entries) = std::fs::read_dir(&self.images_dir) else {
            return Ok(0);
        };
        let mut candidates = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let is_png = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"));
            if is_png && path.is_file() {
                candidates.push(path);
            }
        }
        if candidates.is_empty() {
            return Ok(0);
        }

        let referenced: HashSet<PathBuf> = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| ClipboardError::Storage("sqlite lock poisoned".to_owned()))?;
            let mut stmt = conn
                .prepare_cached(
                    "SELECT image_path FROM clipboard_items WHERE image_path IS NOT NULL",
                )
                .map_err(|err| ClipboardError::Storage(err.to_string()))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|err| ClipboardError::Storage(err.to_string()))?;
            let mut set = HashSet::new();
            for row in rows {
                let path = row.map_err(|err| ClipboardError::Storage(err.to_string()))?;
                set.insert(PathBuf::from(path));
            }
            let in_flight = self
                .in_flight_images
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            set.extend(in_flight.keys().cloned());
            set
        };

        let orphans: Vec<PathBuf> = candidates
            .into_iter()
            .filter(|path| !referenced.contains(path))
            .collect();
        let removed = orphans.len();
        if !orphans.is_empty() {
            remove_orphan_files(&orphans);
        }
        Ok(removed)
    }

    fn prepare_item(
        &self,
        item: NewClipboardItem,
    ) -> Result<(PreparedItem, Option<PathBuf>, Option<InFlightImageGuard>), ClipboardError> {
        match item {
            NewClipboardItem::Text { text, source_app } => {
                if text.trim().is_empty() {
                    return Err(ClipboardError::InvalidInput(
                        "text clipboard item must not be blank".to_owned(),
                    ));
                }
                let class = classify_text(&text);
                let content_hash = hash_with_domain(b"text", text.as_bytes());
                Ok((
                    PreparedItem {
                        kind: class.kind,
                        text_content: Some(text),
                        image_path: None,
                        image_width: None,
                        image_height: None,
                        image_size_bytes: None,
                        color_rgba: class.color_rgba,
                        content_hash,
                        source_app: normalize_source_app(source_app),
                    },
                    None,
                    None,
                ))
            }
            NewClipboardItem::Image {
                png_bytes,
                width,
                height,
                source_app,
            } => {
                if png_bytes.is_empty() || width == 0 || height == 0 {
                    return Err(ClipboardError::InvalidInput(
                        "image clipboard item requires non-empty PNG bytes and positive dimensions"
                            .to_owned(),
                    ));
                }
                let max_image_bytes = self.max_image_cache_bytes.load(Ordering::Relaxed);
                let byte_len = png_bytes.len() as u64;
                if byte_len > max_image_bytes {
                    return Err(ClipboardError::InvalidInput(format!(
                        "image payload ({byte_len} bytes) exceeds configured image cache budget ({max_image_bytes} bytes)"
                    )));
                }
                let content_hash = hash_with_domain(b"img", &png_bytes);
                let path = self.images_dir.join(format!("{content_hash}.png"));
                let guard = InFlightImageGuard::acquire(&self.in_flight_images, path.clone());
                let mut wrote_new = None;
                let existing_intact = std::fs::metadata(&path)
                    .is_ok_and(|meta| meta.is_file() && meta.len() == byte_len);
                if !existing_intact {
                    common::write_bytes_atomic(&path, &png_bytes)
                        .map_err(|err| ClipboardError::Io(err.to_string()))?;
                    wrote_new = Some(path.clone());
                }
                Ok((
                    PreparedItem {
                        kind: ContentKind::Image,
                        text_content: None,
                        image_path: Some(path.to_string_lossy().into_owned()),
                        image_width: Some(i64::from(width)),
                        image_height: Some(i64::from(height)),
                        image_size_bytes: Some(i64::try_from(byte_len).unwrap_or(i64::MAX)),
                        color_rgba: None,
                        content_hash,
                        source_app: normalize_source_app(source_app),
                    },
                    wrote_new,
                    Some(guard),
                ))
            }
        }
    }
}

fn prune_image_budget_in_tx(
    tx: &rusqlite::Transaction<'_>,
    max_bytes: u64,
    keep_id: Option<i64>,
) -> Result<Vec<PathBuf>, ClipboardError> {
    let rows: Vec<(i64, String, bool, u64)> = {
        let mut stmt = tx
            .prepare_cached(
                "SELECT id, image_path, pinned, COALESCE(image_size_bytes, 0)
                 FROM clipboard_items
                 WHERE image_path IS NOT NULL
                 ORDER BY updated_at_ms ASC, id ASC",
            )
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        let mapped = stmt
            .query_map([], |row| {
                let size_i64: i64 = row.get(3)?;
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)? != 0,
                    size_i64.max(0) as u64,
                ))
            })
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        let mut out = Vec::new();
        for row in mapped {
            out.push(row.map_err(|err| ClipboardError::Storage(err.to_string()))?);
        }
        out
    };

    let mut total_bytes: u64 = rows
        .iter()
        .fold(0u64, |acc, (_, _, _, size)| acc.saturating_add(*size));
    if total_bytes <= max_bytes {
        return Ok(Vec::new());
    }

    let mut ids_to_delete = Vec::new();
    let mut orphans = Vec::new();
    for (id, path_str, pinned, size) in rows {
        if total_bytes <= max_bytes {
            break;
        }
        if pinned || keep_id == Some(id) {
            continue;
        }
        ids_to_delete.push(id);
        orphans.push(PathBuf::from(path_str));
        total_bytes = total_bytes.saturating_sub(size);
    }

    if !ids_to_delete.is_empty() {
        delete_ids_in_tx(tx, &ids_to_delete)?;
    }
    Ok(orphans)
}
