use thiserror::Error;

/// Errors emitted by `core-state` operations.
#[derive(Debug, Error)]
pub enum CoreStateError {
    /// The application command channel has been closed.
    #[error("application command channel closed")]
    CommandChannelClosed,
    /// Broadcasting a state event failed.
    #[error("failed to broadcast state event")]
    EventBroadcastFailed,
    /// Reading or writing `config.toml` failed.
    #[error("config I/O error: {0}")]
    ConfigIo(String),
    /// Parsing or serializing `config.toml` failed.
    #[error("config parse error: {0}")]
    ConfigParse(String),
}
