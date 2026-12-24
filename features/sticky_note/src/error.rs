use thiserror::Error;

/// Errors returned by sticky note SQLite storage operations.
#[derive(Debug, Error)]
pub enum StickyNoteError {
    #[error("sticky note database error: {0}")]
    Db(#[from] plugins_db::PluginsDbError),
    #[error("sticky note SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
}
