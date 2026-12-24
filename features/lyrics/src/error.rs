use thiserror::Error;

/// Errors emitted by the bilingual lyric engine, cache, and providers.
#[derive(Debug, Error)]
pub enum LyricsError {
    /// No matching synchronized lyrics were found.
    #[error("lyrics not found")]
    NotFound,
    /// Fetched lyrics duration differed from the active track beyond tolerance.
    #[error("lyric track duration mismatch")]
    DurationMismatch,
    /// Local SQLite lyric cache operation failed.
    #[error("lyric cache failed: {0}")]
    CacheFailed(String),
    /// Underlying lyric provider request or parse failed.
    #[error("lyric provider failed: {0}")]
    ProviderFailed(String),
}
