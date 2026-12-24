use thiserror::Error;

/// Errors returned by semantic clipboard storage and validation operations.
#[derive(Debug, Error)]
pub enum ClipboardError {
    /// A SQLite query, transaction, or FTS5 operation failed.
    #[error("clipboard storage error: {0}")]
    Storage(String),
    /// A filesystem operation on cached image files failed.
    #[error("clipboard io error: {0}")]
    Io(String),
    /// Caller supplied an empty or invalid clipboard item.
    #[error("invalid clipboard item: {0}")]
    InvalidInput(String),
}
