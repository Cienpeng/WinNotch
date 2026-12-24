use thiserror::Error;

/// Errors returned while resolving, pinning, or tracking top-level windows.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PinError {
    #[error("no active foreground window found")]
    NoActiveWindow,

    #[error("cannot pin WinNotch or system shell window")]
    ForbiddenWindow,

    #[error("target window is hidden, minimized, or on another virtual desktop")]
    WindowNotVisible,

    #[error("access denied (target window may be elevated)")]
    AccessDenied,

    #[error("pin-window tracking service is unavailable")]
    ServiceUnavailable,

    #[error("platform window call failed: {0}")]
    PlatformFailed(String),
}
