use std::path::Path;

use common::sqlite::count_table_readonly;
use rusqlite::Connection;

use crate::BlackholeError;

const BLACKHOLE_SCHEMA_VERSION: i32 = 1;

/// Migrates `stashed_files` schema once, skipping `PRAGMA table_info` on up-to-date databases.
pub(crate) fn migrate_schema(conn: &Connection) -> Result<(), BlackholeError> {
    let version: i32 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .map_err(|err| BlackholeError::Storage(err.to_string()))?;
    if version >= BLACKHOLE_SCHEMA_VERSION {
        return Ok(());
    }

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
    conn.execute_batch(&format!(
        "PRAGMA user_version = {BLACKHOLE_SCHEMA_VERSION};"
    ))
    .map_err(|err| BlackholeError::Storage(err.to_string()))?;
    Ok(())
}

/// Counts stashed index rows at `path` in read-only mode (returns `0` if missing).
pub(crate) fn count_readonly(path: &Path) -> Result<usize, BlackholeError> {
    Ok(count_table_readonly(path, "stashed_files").unwrap_or(0))
}
