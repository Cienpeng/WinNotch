use thiserror::Error;

/// Errors emitted by the Sticker Board (`贴图板`) module.
#[derive(Debug, Error)]
pub enum StickerError {
    #[error("sticker store I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("sticker database error: {0}")]
    Db(#[from] plugins_db::PluginsDbError),
    #[error("sticker SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("invalid or unreadable image: {0}")]
    Image(String),
    #[error("unsupported image format")]
    UnsupportedFormat,
    #[error("sticker memory state lock poisoned")]
    LockPoisoned,
}
