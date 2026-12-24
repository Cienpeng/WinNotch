use thiserror::Error;

/// Errors returned by Windows SMTC media session monitoring and controls.
#[derive(Debug, Error)]
pub enum MediaSmtcError {
    /// No active SMTC session is currently bound.
    #[error("no active media session")]
    NoActiveSession,
    /// SMTC backend is unsupported on the current platform.
    #[error("SMTC backend is unsupported on this platform")]
    UnsupportedPlatform,
    /// COM multithreaded apartment initialization failed.
    #[error("COM initialization failed: {0}")]
    ComInitFailed(String),
    /// A WinRT SMTC or stream API call failed.
    #[error("SMTC WinRT operation failed: {0}")]
    WinRtError(String),
    /// The background SMTC worker thread stopped unexpectedly.
    #[error("SMTC worker thread exited unexpectedly")]
    WorkerDisconnected,
    /// Transport control command failed.
    #[error("media transport command failed: {0}")]
    CommandFailed(String),
}

#[cfg(target_os = "windows")]
impl From<windows::core::Error> for MediaSmtcError {
    fn from(err: windows::core::Error) -> Self {
        Self::WinRtError(err.to_string())
    }
}
