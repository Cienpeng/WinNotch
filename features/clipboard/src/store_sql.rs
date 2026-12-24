use std::path::PathBuf;

use rusqlite::{Transaction, params};

use crate::{ClipboardError, ClipboardItem, ContentKind};

pub(super) const CLIPBOARD_SCHEMA_VERSION: i32 = 2;

pub(super) const PRAGMA_SQL: &str = "
PRAGMA auto_vacuum = INCREMENTAL;
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA busy_timeout = 5000;
PRAGMA cache_size = -512;
PRAGMA temp_store = MEMORY;
PRAGMA wal_autocheckpoint = 16;
PRAGMA journal_size_limit = 65536;
";

pub(super) const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS clipboard_items (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    kind          TEXT NOT NULL,
    text_content  TEXT,
    image_path    TEXT,
    image_width   INTEGER,
    image_height  INTEGER,
    color_rgba    INTEGER,
    content_hash  TEXT NOT NULL UNIQUE,
    source_app    TEXT,
    pinned        INTEGER NOT NULL DEFAULT 0,
    updated_at_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_clipboard_order
    ON clipboard_items (pinned DESC, updated_at_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_clipboard_kind_order
    ON clipboard_items (kind, pinned DESC, updated_at_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_clipboard_updated_at
    ON clipboard_items (updated_at_ms DESC);

CREATE VIRTUAL TABLE IF NOT EXISTS clipboard_fts USING fts5(
    text_content,
    source_app,
    content='clipboard_items',
    content_rowid='id',
    tokenize='trigram'
);

CREATE TRIGGER IF NOT EXISTS clipboard_items_ai AFTER INSERT ON clipboard_items BEGIN
    INSERT INTO clipboard_fts(rowid, text_content, source_app)
    VALUES (new.id, COALESCE(new.text_content, ''), COALESCE(new.source_app, ''));
END;

CREATE TRIGGER IF NOT EXISTS clipboard_items_ad AFTER DELETE ON clipboard_items BEGIN
    INSERT INTO clipboard_fts(clipboard_fts, rowid, text_content, source_app)
    VALUES ('delete', old.id, COALESCE(old.text_content, ''), COALESCE(old.source_app, ''));
END;

CREATE TRIGGER IF NOT EXISTS clipboard_items_au
AFTER UPDATE OF text_content, source_app ON clipboard_items
WHEN old.text_content IS NOT new.text_content OR old.source_app IS NOT new.source_app
BEGIN
    INSERT INTO clipboard_fts(clipboard_fts, rowid, text_content, source_app)
    VALUES ('delete', old.id, COALESCE(old.text_content, ''), COALESCE(old.source_app, ''));
    INSERT INTO clipboard_fts(rowid, text_content, source_app)
    VALUES (new.id, COALESCE(new.text_content, ''), COALESCE(new.source_app, ''));
END;
";

pub(super) const MIGRATE_AU_TRIGGER_SQL: &str = "
DROP TRIGGER IF EXISTS clipboard_items_au;
CREATE TRIGGER clipboard_items_au
AFTER UPDATE OF text_content, source_app ON clipboard_items
WHEN old.text_content IS NOT new.text_content OR old.source_app IS NOT new.source_app
BEGIN
    INSERT INTO clipboard_fts(clipboard_fts, rowid, text_content, source_app)
    VALUES ('delete', old.id, COALESCE(old.text_content, ''), COALESCE(old.source_app, ''));
    INSERT INTO clipboard_fts(rowid, text_content, source_app)
    VALUES (new.id, COALESCE(new.text_content, ''), COALESCE(new.source_app, ''));
END;
PRAGMA user_version = 2;
";

pub(super) struct PreparedItem {
    pub(super) kind: ContentKind,
    pub(super) text_content: Option<String>,
    pub(super) image_path: Option<String>,
    pub(super) image_width: Option<i64>,
    pub(super) image_height: Option<i64>,
    pub(super) color_rgba: Option<[u8; 4]>,
    pub(super) content_hash: String,
    pub(super) source_app: Option<String>,
}

pub(super) struct UpsertedRow {
    pub(super) id: i64,
    pub(super) pinned: bool,
    pub(super) source_app: Option<String>,
    pub(super) image_path: Option<String>,
    pub(super) image_width: Option<i64>,
    pub(super) image_height: Option<i64>,
}

pub(super) fn upsert_in_tx(
    tx: &Transaction<'_>,
    item: &PreparedItem,
    ts: i64,
) -> Result<UpsertedRow, ClipboardError> {
    let color_int = item
        .color_rgba
        .map(|rgba| i64::from(u32::from_be_bytes(rgba)));
    let row = tx
        .query_row(
            "INSERT INTO clipboard_items (
                kind, text_content, image_path, image_width, image_height,
                color_rgba, content_hash, source_app, pinned, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9)
             ON CONFLICT(content_hash) DO UPDATE SET
                 kind = excluded.kind,
                 image_path = COALESCE(excluded.image_path, clipboard_items.image_path),
                 image_width = COALESCE(excluded.image_width, clipboard_items.image_width),
                 image_height = COALESCE(excluded.image_height, clipboard_items.image_height),
                 color_rgba = excluded.color_rgba,
                 source_app = COALESCE(excluded.source_app, clipboard_items.source_app),
                 updated_at_ms = excluded.updated_at_ms
             RETURNING id, pinned, source_app, image_path, image_width, image_height",
            params![
                item.kind.as_str(),
                item.text_content,
                item.image_path,
                item.image_width,
                item.image_height,
                color_int,
                item.content_hash,
                item.source_app,
                ts,
            ],
            |row| {
                let pinned_i64: i64 = row.get(1)?;
                Ok(UpsertedRow {
                    id: row.get(0)?,
                    pinned: pinned_i64 != 0,
                    source_app: row.get(2)?,
                    image_path: row.get(3)?,
                    image_width: row.get(4)?,
                    image_height: row.get(5)?,
                })
            },
        )
        .map_err(|err| ClipboardError::Storage(err.to_string()))?;
    Ok(row)
}

pub(super) fn prune_excess_in_tx(
    tx: &Transaction<'_>,
    max_items: usize,
    keep_id: Option<i64>,
) -> Result<Vec<String>, ClipboardError> {
    let total: i64 = tx
        .query_row("SELECT COUNT(*) FROM clipboard_items", [], |row| row.get(0))
        .map_err(|err| ClipboardError::Storage(err.to_string()))?;
    let excess = (total.max(0) as usize).saturating_sub(max_items);
    if excess == 0 {
        return Ok(Vec::new());
    }

    let mut ids = Vec::new();
    let mut paths = Vec::new();
    if let Some(protected) = keep_id {
        let mut stmt = tx
            .prepare(
                "SELECT id, image_path FROM clipboard_items
                 WHERE pinned = 0 AND id != ?1
                 ORDER BY updated_at_ms ASC, id ASC
                 LIMIT ?2",
            )
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        let rows = stmt
            .query_map(params![protected, excess as i64], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?))
            })
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        for row in rows {
            let (id, path) = row.map_err(|err| ClipboardError::Storage(err.to_string()))?;
            ids.push(id);
            if let Some(p) = path {
                paths.push(p);
            }
        }
    } else {
        let mut stmt = tx
            .prepare(
                "SELECT id, image_path FROM clipboard_items
                 WHERE pinned = 0
                 ORDER BY updated_at_ms ASC, id ASC
                 LIMIT ?1",
            )
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        let rows = stmt
            .query_map(params![excess as i64], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?))
            })
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
        for row in rows {
            let (id, path) = row.map_err(|err| ClipboardError::Storage(err.to_string()))?;
            ids.push(id);
            if let Some(p) = path {
                paths.push(p);
            }
        }
    }

    for id in ids {
        tx.execute("DELETE FROM clipboard_items WHERE id = ?1", params![id])
            .map_err(|err| ClipboardError::Storage(err.to_string()))?;
    }
    Ok(paths)
}

pub(super) fn query_unpinned_image_paths(
    tx: &Transaction<'_>,
) -> Result<Vec<String>, ClipboardError> {
    let mut stmt = tx
        .prepare(
            "SELECT image_path FROM clipboard_items WHERE pinned = 0 AND image_path IS NOT NULL",
        )
        .map_err(|err| ClipboardError::Storage(err.to_string()))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|err| ClipboardError::Storage(err.to_string()))?;
    let mut paths = Vec::new();
    for row in rows {
        paths.push(row.map_err(|err| ClipboardError::Storage(err.to_string()))?);
    }
    Ok(paths)
}

pub(super) fn remove_orphan_files(paths: &[PathBuf]) {
    for path in paths {
        if let Err(err) = std::fs::remove_file(path)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(?err, ?path, "[clipboard] failed to remove orphan PNG cache");
        }
    }
}

pub(super) fn row_to_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<ClipboardItem> {
    let kind_str: String = row.get(1)?;
    let image_path_str: Option<String> = row.get(3)?;
    let width_i64: Option<i64> = row.get(4)?;
    let height_i64: Option<i64> = row.get(5)?;
    let color_i64: Option<i64> = row.get(6)?;
    let pinned_i64: i64 = row.get(9)?;
    Ok(ClipboardItem {
        id: row.get(0)?,
        kind: ContentKind::from_db(&kind_str),
        text_content: row.get(2)?,
        image_path: image_path_str.map(PathBuf::from),
        image_width: width_i64.and_then(|v| u32::try_from(v).ok()),
        image_height: height_i64.and_then(|v| u32::try_from(v).ok()),
        color_rgba: color_i64
            .and_then(|v| u32::try_from(v).ok())
            .map(u32::to_be_bytes),
        content_hash: row.get(7)?,
        source_app: row.get(8)?,
        pinned: pinned_i64 != 0,
        updated_at_ms: row.get(10)?,
    })
}

pub(super) fn normalize_source_app(source_app: Option<String>) -> Option<String> {
    source_app
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub(super) fn escape_like_pattern(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}
