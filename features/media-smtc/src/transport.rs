use std::time::Duration;

use windows::Media::Control::GlobalSystemMediaTransportControlsSession as SmtcSession;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput,
    VIRTUAL_KEY, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
};

use crate::PlaybackStatus;
use crate::worker::WorkerCommand;

const SMTC_TRANSPORT_TIMEOUT: Duration = Duration::from_secs(3);

fn send_media_key_fallback(vk: VIRTUAL_KEY) -> bool {
    let down = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: KEYEVENTF_EXTENDEDKEY,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let up = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [down, up];
    // SAFETY: `inputs` is a valid stack slice of two initialized Win32 keyboard INPUT structs.
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    sent == inputs.len() as u32
}

async fn eval_smtc_op<F>(app: &str, method: &str, op_res: windows::core::Result<F>) -> bool
where
    F: std::future::IntoFuture<Output = windows::core::Result<bool>>,
{
    match op_res {
        Ok(op) => match tokio::time::timeout(SMTC_TRANSPORT_TIMEOUT, op).await {
            Ok(Ok(true)) => {
                tracing::debug!(app = %app, method, "[smtc-worker] SMTC command succeeded");
                true
            }
            Ok(Ok(false)) => {
                tracing::warn!(
                    app = %app,
                    method,
                    "[smtc-worker] SMTC command returned false"
                );
                false
            }
            Ok(Err(err)) => {
                tracing::warn!(
                    app = %app,
                    method,
                    ?err,
                    "[smtc-worker] SMTC command await failed"
                );
                false
            }
            Err(_) => {
                tracing::warn!(
                    app = %app,
                    method,
                    "[smtc-worker] SMTC command timed out"
                );
                false
            }
        },
        Err(err) => {
            tracing::warn!(
                app = %app,
                method,
                ?err,
                "[smtc-worker] SMTC command call failed"
            );
            false
        }
    }
}

/// Dispatches an async SMTC transport command on the worker's `LocalSet`, falling back to
/// hardware media virtual keys when WinRT rejects or times out.
pub(crate) fn dispatch_transport_command(
    session: SmtcSession,
    source_app_id: String,
    current_status: Option<PlaybackStatus>,
    cmd: WorkerCommand,
) {
    tokio::task::spawn_local(async move {
        match cmd {
            WorkerCommand::PlayPause => {
                let primary_ok = if current_status == Some(PlaybackStatus::Playing) {
                    eval_smtc_op(&source_app_id, "TryPauseAsync", session.TryPauseAsync()).await
                } else {
                    eval_smtc_op(&source_app_id, "TryPlayAsync", session.TryPlayAsync()).await
                };
                if primary_ok {
                    return;
                }
                let toggle_ok = eval_smtc_op(
                    &source_app_id,
                    "TryTogglePlayPauseAsync",
                    session.TryTogglePlayPauseAsync(),
                )
                .await;
                if !toggle_ok {
                    let fallback_ok = send_media_key_fallback(VK_MEDIA_PLAY_PAUSE);
                    tracing::debug!(
                        app = %source_app_id,
                        action = "PlayPause",
                        fallback_vk = "VK_MEDIA_PLAY_PAUSE",
                        fallback_ok,
                        "[smtc-worker] dispatched system media key fallback"
                    );
                }
            }
            WorkerCommand::Next => {
                if eval_smtc_op(
                    &source_app_id,
                    "TrySkipNextAsync",
                    session.TrySkipNextAsync(),
                )
                .await
                {
                    return;
                }
                let fallback_ok = send_media_key_fallback(VK_MEDIA_NEXT_TRACK);
                tracing::debug!(
                    app = %source_app_id,
                    action = "Next",
                    fallback_vk = "VK_MEDIA_NEXT_TRACK",
                    fallback_ok,
                    "[smtc-worker] dispatched system media key fallback"
                );
            }
            WorkerCommand::Previous => {
                if eval_smtc_op(
                    &source_app_id,
                    "TrySkipPreviousAsync",
                    session.TrySkipPreviousAsync(),
                )
                .await
                {
                    return;
                }
                let fallback_ok = send_media_key_fallback(VK_MEDIA_PREV_TRACK);
                tracing::debug!(
                    app = %source_app_id,
                    action = "Previous",
                    fallback_vk = "VK_MEDIA_PREV_TRACK",
                    fallback_ok,
                    "[smtc-worker] dispatched system media key fallback"
                );
            }
            WorkerCommand::UpdateFilter(_)
            | WorkerCommand::SetPaused(_)
            | WorkerCommand::Shutdown => {}
        }
    });
}
