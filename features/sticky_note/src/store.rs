use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use plugins_db::PluginsDb;
use rusqlite::{OptionalExtension as _, Row, params};

use crate::{StickyNote, StickyNoteError};

const FREELIST_RECLAIM_THRESHOLD_PAGES: i64 = 64;

const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS sticky_notes (
    id         TEXT PRIMARY KEY,
    text       TEXT NOT NULL,
    pinned     INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    sort_order INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_sticky_notes_order
    ON sticky_notes (sort_order DESC);
CREATE INDEX IF NOT EXISTS idx_sticky_notes_pinned
    ON sticky_notes (sort_order DESC)
    WHERE pinned != 0;
";

/// Thread-safe, cheaply cloneable sticky-note service backed by the `sticky_notes` table
/// inside the shared `plugins.db` SQLite database.
#[derive(Clone, Debug)]
pub struct StickyNoteService {
    db: PluginsDb,
    next_seq: Arc<AtomicU64>,
}

impl StickyNoteService {
    /// Initializes the `sticky_notes` table on an existing shared [`PluginsDb`].
    pub fn open_shared(db: PluginsDb) -> Result<Self, StickyNoteError> {
        db.with_conn(|conn| {
            conn.execute_batch(SCHEMA_SQL)?;
            normalize_duplicate_pins(conn)?;
            Ok::<_, StickyNoteError>(())
        })?;
        Ok(Self {
            db,
            next_seq: Arc::new(AtomicU64::new(1)),
        })
    }

    /// Opens the default `%LOCALAPPDATA%/WinNotch/plugins.db` and initializes `sticky_notes`.
    pub fn open_default() -> Result<Self, StickyNoteError> {
        Self::open_shared(PluginsDb::open_default()?)
    }

    /// Opens an isolated SQLite database at `path` (useful for tests or standalone usage).
    pub fn open(path: &Path) -> Result<Self, StickyNoteError> {
        Self::open_shared(PluginsDb::open(path)?)
    }

    /// Creates an isolated in-memory database (primarily for unit tests).
    pub fn open_in_memory() -> Result<Self, StickyNoteError> {
        Self::open_shared(PluginsDb::open_in_memory()?)
    }

    /// Returns all sticky notes ordered from newest to oldest.
    pub fn list(&self) -> Result<Vec<StickyNote>, StickyNoteError> {
        self.db.with_conn(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT id, text, pinned, created_at
                 FROM sticky_notes
                 ORDER BY sort_order DESC",
            )?;
            let rows = stmt.query_map([], row_to_note)?;
            let mut notes = Vec::new();
            for row in rows {
                notes.push(row?);
            }
            Ok(notes)
        })
    }

    /// Returns the unique note currently pinned to the top notch, if any.
    pub fn active_pinned(&self) -> Result<Option<StickyNote>, StickyNoteError> {
        self.db.with_conn(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT id, text, pinned, created_at
                 FROM sticky_notes
                 WHERE pinned != 0
                 ORDER BY sort_order DESC
                 LIMIT 1",
            )?;
            let note = stmt.query_row([], row_to_note).optional()?;
            Ok(note)
        })
    }

    /// Trims `text`, rejects blank input, and prepends a new note to the top of the list.
    ///
    /// Returns `Ok(None)` when the trimmed text is empty.
    pub fn add(&self, text: &str) -> Result<Option<StickyNote>, StickyNoteError> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let now_ms = current_unix_millis();
        let created_at = now_ms / 1_000;
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed);
        let id = format!("sn-{now_ms}-{seq}");
        let note = StickyNote::new(id, trimmed.to_owned(), created_at);

        self.db.with_conn_mut(|conn| {
            let tx = conn.transaction()?;
            let next_order: i64 = tx
                .prepare_cached("SELECT COALESCE(MAX(sort_order), 0) + 1 FROM sticky_notes")?
                .query_row([], |row| row.get(0))?;
            tx.prepare_cached(
                "INSERT INTO sticky_notes (id, text, pinned, created_at, sort_order)
                 VALUES (?1, ?2, 0, ?3, ?4)",
            )?
            .execute(params![
                note.id(),
                note.text(),
                created_at as i64,
                next_order
            ])?;
            tx.commit()?;
            Ok::<_, StickyNoteError>(())
        })?;
        Ok(Some(note))
    }

    /// Pins `id` while atomically unpinning every other note (single-pinned mutex).
    ///
    /// Returns `Ok(true)` when state changed, or `Ok(false)` when `id` does not exist or was
    /// already the sole pinned note.
    pub fn pin(&self, id: &str) -> Result<bool, StickyNoteError> {
        self.db.with_conn_mut(|conn| {
            let tx = conn.transaction()?;
            let current: Option<i64> = tx
                .prepare_cached("SELECT pinned FROM sticky_notes WHERE id = ?1")?
                .query_row(params![id], |row| row.get(0))
                .optional()?;
            let Some(pinned_val) = current else {
                return Ok(false);
            };
            let other_pinned: i64 = tx
                .prepare_cached("SELECT COUNT(*) FROM sticky_notes WHERE pinned != 0 AND id != ?1")?
                .query_row(params![id], |row| row.get(0))?;
            if pinned_val != 0 && other_pinned == 0 {
                return Ok(false);
            }
            tx.prepare_cached("UPDATE sticky_notes SET pinned = 0 WHERE pinned != 0")?
                .execute([])?;
            tx.prepare_cached("UPDATE sticky_notes SET pinned = 1 WHERE id = ?1")?
                .execute(params![id])?;
            tx.commit()?;
            Ok(true)
        })
    }

    /// Unpins `id`, keeping it in the list.
    pub fn unpin(&self, id: &str) -> Result<bool, StickyNoteError> {
        self.db.with_conn(|conn| {
            let changed = conn
                .prepare_cached("UPDATE sticky_notes SET pinned = 0 WHERE id = ?1 AND pinned != 0")?
                .execute(params![id])?;
            Ok(changed > 0)
        })
    }

    /// Unpins whichever note is currently pinned, keeping it in the list.
    pub fn unpin_active(&self) -> Result<bool, StickyNoteError> {
        self.db.with_conn(|conn| {
            let changed = conn
                .prepare_cached("UPDATE sticky_notes SET pinned = 0 WHERE pinned != 0")?
                .execute([])?;
            Ok(changed > 0)
        })
    }

    /// Deletes the note with `id` (automatically clearing notch display if pinned).
    pub fn delete(&self, id: &str) -> Result<bool, StickyNoteError> {
        let deleted = self.db.with_conn(|conn| {
            let changed = conn
                .prepare_cached("DELETE FROM sticky_notes WHERE id = ?1")?
                .execute(params![id])?;
            Ok::<_, StickyNoteError>(changed > 0)
        })?;
        if deleted {
            let _ = self
                .db
                .incremental_vacuum_if_fragmented(FREELIST_RECLAIM_THRESHOLD_PAGES);
        }
        Ok(deleted)
    }

    /// Deletes all sticky notes and returns how many rows were removed.
    pub fn clear(&self) -> Result<usize, StickyNoteError> {
        let removed = self.db.with_conn(|conn| {
            let changed = conn.execute("DELETE FROM sticky_notes", [])?;
            Ok::<_, StickyNoteError>(changed)
        })?;
        let _ = self.db.incremental_vacuum();
        Ok(removed)
    }

    /// Returns `(row_count, logical_bytes)` estimated from the `sticky_notes` table.
    pub fn usage(&self) -> Result<(usize, u64), StickyNoteError> {
        self.db.with_conn(|conn| {
            let (count, bytes): (i64, i64) = conn
                .prepare_cached(
                    "SELECT COUNT(*),
                            COALESCE(SUM(LENGTH(CAST(id AS BLOB)) + LENGTH(CAST(text AS BLOB)) + 24), 0)
                     FROM sticky_notes",
                )?
                .query_row([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            Ok((count.max(0) as usize, bytes.max(0) as u64))
        })
    }
}

fn normalize_duplicate_pins(conn: &rusqlite::Connection) -> Result<(), rusqlite::Error> {
    let first_pinned: Option<String> = conn
        .prepare_cached(
            "SELECT id FROM sticky_notes WHERE pinned != 0 ORDER BY sort_order DESC LIMIT 1",
        )?
        .query_row([], |row| row.get(0))
        .optional()?;
    if let Some(keep_id) = first_pinned {
        conn.prepare_cached("UPDATE sticky_notes SET pinned = 0 WHERE pinned != 0 AND id != ?1")?
            .execute(params![keep_id])?;
    }
    Ok(())
}

fn row_to_note(row: &Row<'_>) -> rusqlite::Result<StickyNote> {
    let id: String = row.get(0)?;
    let text: String = row.get(1)?;
    let pinned_i64: i64 = row.get(2)?;
    let created_at_i64: i64 = row.get(3)?;
    let mut note = StickyNote::new(id, text, created_at_i64.max(0) as u64);
    note.set_pinned(pinned_i64 != 0);
    Ok(note)
}

fn current_unix_millis() -> u64 {
    common::current_time_ms().max(0) as u64
}
