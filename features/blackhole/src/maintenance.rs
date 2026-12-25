use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use crate::BlackholeError;

/// Ensures the `tag` column exists on `stashed_files`, migrating legacy tables in place.
pub(crate) fn ensure_tag_column(conn: &Connection) -> Result<(), BlackholeError> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(stashed_files)")
        .map_err(|err| BlackholeError::Storage(err.to_string()))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| BlackholeError::Storage(err.to_string()))?;

    let mut has_tag = false;
    for col in rows {
        let name = col.map_err(|err| BlackholeError::Storage(err.to_string()))?;
        if name.eq_ignore_ascii_case("tag") {
            has_tag = true;
            break;
        }
    }
    drop(stmt);

    if !has_tag {
        conn.execute("ALTER TABLE stashed_files ADD COLUMN tag TEXT", [])
            .map_err(|err| BlackholeError::Storage(err.to_string()))?;
    }
    Ok(())
}

/// Counts stashed index rows at `path` in read-only mode (returns `0` if missing).
pub(crate) fn count_readonly(path: &Path) -> Result<usize, BlackholeError> {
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

/// Reclaims freed SQLite pages and truncates the WAL file.
pub(crate) fn reclaim_sqlite_space(conn: &Connection) {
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
