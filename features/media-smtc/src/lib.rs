#[cfg(target_os = "windows")]
mod com_guards;
mod controller;
mod error;
mod model;
mod session_picker;
mod thumbnail;
mod timeline;
#[cfg(target_os = "windows")]
mod transport;
mod worker;

pub use controller::{MediaController, SmtcController};
pub use error::MediaSmtcError;
pub use model::{MediaSessionState, MediaSnapshot, PlaybackStatus};
pub use session_picker::{SessionCandidate, SessionFilterConfig, friendly_app_name};
pub use timeline::MediaTimeline;

/// Starts the dedicated WinRT MTA SMTC background monitor and returns a thread-safe controller.
pub fn start_smtc_monitor(filter: SessionFilterConfig) -> Result<SmtcController, MediaSmtcError> {
    let (state_rx, cmd_tx) = worker::spawn_worker(filter)?;
    Ok(SmtcController::new(state_rx, cmd_tx))
}
