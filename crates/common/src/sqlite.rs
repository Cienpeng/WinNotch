use std::path::Path;

use rusqlite::{Connection, OpenFlags};

/// Configuration for initializing a WinNotch SQLite connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SqlitePragmaOptions {
    /// Page cache limit in KiB (applied as negative `PRAGMA cache_size`).
    pub cache_size_kib: u32,
    /// WAL autocheckpoint threshold in 4 KiB pages (default 256 = 1 MiB).
    pub wal_autocheckpoint_pages: u32,
    /// Upper bound on WAL/journal file retention in bytes after checkpoint.
    pub journal_size_limit_bytes: u64,
    /// Busy lock wait timeout in milliseconds (always applied FIRST before WAL switch).
    pub busy_timeout_ms: u32,
}

impl Default for SqlitePragmaOptions {
    fn default() -> Self {
        Self {
            cache_size_kib: 512,
            wal_autocheckpoint_pages: 256,
            journal_size_limit_bytes: 2 * 1024 * 1024,
            busy_timeout_ms: 5000,
        }
    }
}

impl SqlitePragmaOptions {
    /// Preset for FTS5-backed search databases (larger page cache for trigram index).
    pub const fn fts_heavy() -> Self {
        Self {
            cache_size_kib: 2048,
            wal_autocheckpoint_pages: 256,
            journal_size_limit_bytes: 2 * 1024 * 1024,
            busy_timeout_ms: 5000,
        }
    }
}

/// Applies WinNotch standard SQLite PRAGMAs in safe order (`busy_timeout` FIRST).
pub fn apply_pragmas(conn: &Connection, opts: SqlitePragmaOptions) -> rusqlite::Result<()> {
    let sql = format!(
        "PRAGMA busy_timeout = {};
         PRAGMA auto_vacuum = INCREMENTAL;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA cache_size = -{};
         PRAGMA temp_store = MEMORY;
         PRAGMA wal_autocheckpoint = {};
         PRAGMA journal_size_limit = {};",
        opts.busy_timeout_ms,
        opts.cache_size_kib,
        opts.wal_autocheckpoint_pages,
        opts.journal_size_limit_bytes,
    );
    conn.execute_batch(&sql)
}

/// Reclaims freed pages via incremental vacuum and optionally truncates the WAL file.
pub fn reclaim_sqlite_space(conn: &Connection, truncate_wal: bool) {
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
    if truncate_wal {
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    } else {
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
    }
    let _ = conn.execute_batch("PRAGMA optimize;");
}

/// Reclaims freed pages only when `freelist_count >= min_freelist_pages`.
pub fn reclaim_sqlite_space_if_fragmented(conn: &Connection, min_freelist_pages: i64) {
    let freelist: i64 = conn
        .query_row("PRAGMA freelist_count;", [], |row| row.get(0))
        .unwrap_or(0);
    if freelist >= min_freelist_pages.max(1) {
        reclaim_sqlite_space(conn, false);
    }
}

/// Percent-encodes a filesystem path for safe use inside a `file:...` SQLite URI.
pub fn percent_encode_sqlite_uri_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '?' => out.push_str("%3F"),
            '#' => out.push_str("%23"),
            _ => out.push(ch),
        }
    }
    out
}

/// Counts rows in `table_name` from an existing SQLite database without creating or modifying files.
///
/// Uses a read-only connection with `busy_timeout` first (respecting live WAL writers),
/// and only falls back to a percent-encoded `immutable=1` URI if read-only open fails
/// (e.g., on a read-only filesystem where `-shm` cannot be created).
pub fn count_table_readonly(db_path: &Path, table_name: &str) -> Option<usize> {
    if !db_path.is_file() || !is_safe_identifier(table_name) {
        return None;
    }
    let query = format!("SELECT COUNT(*) FROM {table_name}");

    let open_ro = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    );
    if let Ok(conn) = open_ro {
        let _ = conn.execute_batch("PRAGMA busy_timeout = 2500;");
        if let Ok(count) = conn.query_row(&query, [], |row| row.get::<_, i64>(0)) {
            return Some(count.max(0) as usize);
        }
        // Only fall back to immutable=1 when the database is NOT actively WAL-locked;
        // if query failed because table doesn't exist, immutable won't help either.
        return None;
    }

    let uri = format!(
        "file:{}?mode=ro&immutable=1",
        percent_encode_sqlite_uri_path(db_path)
    );
    let conn = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let count: i64 = conn.query_row(&query, [], |row| row.get(0)).ok()?;
    Some(count.max(0) as usize)
}

fn is_safe_identifier(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
