use thiserror::Error;

/// Errors returned by `blackhole` zero-copy file indexing and storage operations.
#[derive(Debug, Error)]
pub enum BlackholeError {
    /// Failed to open, migrate, query, or update the SQLite index database.
    #[error("blackhole storage error: {0}")]
    Storage(String),
    /// Supplied path was empty or could not be normalized for indexing.
    #[error("invalid file path: {0}")]
    InvalidPath(String),
}
