use thiserror::Error;

/// Errors returned by `win-platform` window and display operations.
#[derive(Debug, Error)]
pub enum WinPlatformError {
    /// The supplied raw window handle was null or invalid.
    #[error("invalid window handle")]
    InvalidWindowHandle,
    /// Platform capability is not supported on this OS.
    #[error("unsupported platform for win-platform")]
    UnsupportedPlatform,
    /// A Win32 API call returned a failure status.
    #[error("windows platform call failed: {0}")]
    PlatformCallFailed(String),
}
