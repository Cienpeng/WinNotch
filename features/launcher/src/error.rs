use thiserror::Error;

/// Errors returned by the launcher indexing and matching service.
#[derive(Debug, Error)]
pub enum LauncherError {
    #[error("launcher app index lock poisoned")]
    IndexPoisoned,
}
