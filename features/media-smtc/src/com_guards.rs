use tokio::sync::mpsc;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as SmtcSession,
    GlobalSystemMediaTransportControlsSessionManager as SmtcManager,
};
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

use crate::MediaSmtcError;

/// Internal WinRT callback notifications dispatched onto the SMTC worker loop.
#[derive(Debug, Clone, Copy)]
pub(crate) enum WorkerEvent {
    Sessions,
    CurrentSession,
    MediaProperties(u64),
    PlaybackInfo(u64),
    TimelineProperties(u64),
}

/// RAII guard initializing COM in multithreaded apartment mode for the dedicated SMTC thread.
pub(crate) struct ComMtaGuard {
    should_uninitialize: bool,
}

impl ComMtaGuard {
    pub(crate) fn init() -> Result<Self, MediaSmtcError> {
        // SAFETY: Initializes COM in multithreaded apartment mode on this dedicated worker thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninitialize: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninitialize: false,
            })
        } else {
            Err(MediaSmtcError::ComInitFailed(format!(
                "CoInitializeEx(COINIT_MULTITHREADED) returned {hr:?}"
            )))
        }
    }
}

impl Drop for ComMtaGuard {
    fn drop(&mut self) {
        if self.should_uninitialize {
            // SAFETY: Balanced with CoInitializeEx on the same thread after all WinRT objects drop.
            unsafe { CoUninitialize() };
        }
    }
}

/// RAII subscription guard for `SmtcManager` session-list and current-session change callbacks.
///
/// Registers tokens progressively onto `Self` so partial subscription failure automatically
/// unregisters any already-registered handler in `Drop`.
pub(crate) struct ManagerGuard {
    manager: SmtcManager,
    sessions_token: Option<i64>,
    current_token: Option<i64>,
}

impl ManagerGuard {
    pub(crate) fn subscribe(
        manager: SmtcManager,
        event_tx: &mpsc::UnboundedSender<WorkerEvent>,
    ) -> Result<Self, MediaSmtcError> {
        let mut guard = Self {
            manager,
            sessions_token: None,
            current_token: None,
        };

        let tx_sessions = event_tx.clone();
        guard.sessions_token = Some(guard.manager.SessionsChanged(&TypedEventHandler::new(
            move |_, _| {
                let _ = tx_sessions.send(WorkerEvent::Sessions);
                Ok(())
            },
        ))?);

        let tx_current = event_tx.clone();
        guard.current_token = Some(guard.manager.CurrentSessionChanged(
            &TypedEventHandler::new(move |_, _| {
                let _ = tx_current.send(WorkerEvent::CurrentSession);
                Ok(())
            }),
        )?);

        Ok(guard)
    }
}

impl Drop for ManagerGuard {
    fn drop(&mut self) {
        if let Some(tok) = self.sessions_token.take() {
            let _ = self.manager.RemoveSessionsChanged(tok);
        }
        if let Some(tok) = self.current_token.take() {
            let _ = self.manager.RemoveCurrentSessionChanged(tok);
        }
    }
}

/// RAII subscription guard for a currently bound SMTC session's media, playback, and timeline events.
pub(crate) struct BoundSession {
    pub(crate) generation: u64,
    pub(crate) source_app_id: String,
    pub(crate) session: SmtcSession,
    media_token: Option<i64>,
    playback_token: Option<i64>,
    timeline_token: Option<i64>,
}

impl BoundSession {
    pub(crate) fn bind(
        generation: u64,
        source_app_id: String,
        session: SmtcSession,
        event_tx: &mpsc::UnboundedSender<WorkerEvent>,
    ) -> Result<Self, MediaSmtcError> {
        let mut bound = Self {
            generation,
            source_app_id,
            session,
            media_token: None,
            playback_token: None,
            timeline_token: None,
        };

        let tx_media = event_tx.clone();
        bound.media_token = Some(
            bound
                .session
                .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = tx_media.send(WorkerEvent::MediaProperties(generation));
                    Ok(())
                }))?,
        );

        let tx_playback = event_tx.clone();
        bound.playback_token = Some(bound.session.PlaybackInfoChanged(&TypedEventHandler::new(
            move |_, _| {
                let _ = tx_playback.send(WorkerEvent::PlaybackInfo(generation));
                Ok(())
            },
        ))?);

        let tx_timeline = event_tx.clone();
        bound.timeline_token = Some(bound.session.TimelinePropertiesChanged(
            &TypedEventHandler::new(move |_, _| {
                let _ = tx_timeline.send(WorkerEvent::TimelineProperties(generation));
                Ok(())
            }),
        )?);

        Ok(bound)
    }

    pub(crate) fn unbind(&mut self) {
        if let Some(tok) = self.media_token.take() {
            let _ = self.session.RemoveMediaPropertiesChanged(tok);
        }
        if let Some(tok) = self.playback_token.take() {
            let _ = self.session.RemovePlaybackInfoChanged(tok);
        }
        if let Some(tok) = self.timeline_token.take() {
            let _ = self.session.RemoveTimelinePropertiesChanged(tok);
        }
    }
}

impl Drop for BoundSession {
    fn drop(&mut self) {
        self.unbind();
    }
}
