use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use common::sqlite::{
    SqlitePragmaOptions, apply_pragmas, reclaim_sqlite_space, reclaim_sqlite_space_if_fragmented,
};
use rusqlite::Connection;
use thiserror::Error;

/// File name of the shared lightweight plugin metadata database.
pub const PLUGINS_DB_FILENAME: &str = "plugins.db";

/// Errors returned by the shared `plugins.db` SQLite wrapper.
#[derive(Debug, Error)]
pub enum PluginsDbError {
    #[error("plugins database I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("plugins database SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("plugins database lock poisoned")]
    LockPoisoned,
}

/// Returns the default `plugins.db` path (`%LOCALAPPDATA%/WinNotch/plugins.db`).
pub fn default_db_path() -> PathBuf {
    common::default_data_dir().join(PLUGINS_DB_FILENAME)
}

/// Thread-safe, cheaply cloneable shared SQLite connection for lightweight plugin tables.
#[derive(Clone, Debug)]
pub struct PluginsDb {
    conn: Arc<Mutex<Connection>>,
}

impl PluginsDb {
    /// Opens or initializes the default `%LOCALAPPDATA%/WinNotch/plugins.db`.
    pub fn open_default() -> Result<Self, PluginsDbError> {
        Self::open(&default_db_path())
    }

    /// Opens or initializes a shared plugin database at `path`.
    pub fn open(path: &Path) -> Result<Self, PluginsDbError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::init_conn(conn)
    }

    /// Creates an isolated in-memory database (for unit tests).
    pub fn open_in_memory() -> Result<Self, PluginsDbError> {
        let conn = Connection::open_in_memory()?;
        Self::init_conn(conn)
    }

    fn init_conn(conn: Connection) -> Result<Self, PluginsDbError> {
        apply_pragmas(&conn, SqlitePragmaOptions::default())?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Executes a read/write closure while holding the database mutex.
    pub fn with_conn<T, E>(&self, f: impl FnOnce(&Connection) -> Result<T, E>) -> Result<T, E>
    where
        E: From<PluginsDbError>,
    {
        let guard = self.conn.lock().map_err(|_| PluginsDbError::LockPoisoned)?;
        f(&guard)
    }

    /// Executes a mutable closure (e.g., starting a transaction) while holding the database mutex.
    pub fn with_conn_mut<T, E>(
        &self,
        f: impl FnOnce(&mut Connection) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<PluginsDbError>,
    {
        let mut guard = self.conn.lock().map_err(|_| PluginsDbError::LockPoisoned)?;
        f(&mut guard)
    }

    /// Reclaims freed pages and truncates the WAL file to keep `plugins.db` compact.
    pub fn incremental_vacuum(&self) -> Result<(), PluginsDbError> {
        let guard = self.conn.lock().map_err(|_| PluginsDbError::LockPoisoned)?;
        reclaim_sqlite_space(&guard, true);
        Ok(())
    }

    /// Reclaims freed pages only when fragmentation exceeds `min_freelist_pages`.
    pub fn incremental_vacuum_if_fragmented(
        &self,
        min_freelist_pages: i64,
    ) -> Result<(), PluginsDbError> {
        let guard = self.conn.lock().map_err(|_| PluginsDbError::LockPoisoned)?;
        reclaim_sqlite_space_if_fragmented(&guard, min_freelist_pages);
        Ok(())
    }
}
