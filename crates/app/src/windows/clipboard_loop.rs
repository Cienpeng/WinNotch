use clipboard::NewClipboardItem;
use core_state::{AppCommand, EventBus};
use gpui_kit::{App, AsyncApp};
use win_platform::{ClipboardPayload, ClipboardWatcherReceiver};

use crate::state::AppRuntime;

/// Listens to Win32 `WM_CLIPBOARDUPDATE` snapshots, classifies and persists them in the
/// background executor, and broadcasts refresh notifications via `EventBus`.
pub(crate) fn spawn_clipboard_loop(
    mut rx: ClipboardWatcherReceiver,
    event_bus: EventBus,
    cx: &mut App,
) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        let startup_service = cx.update(|app_cx| app_cx.global::<AppRuntime>().clipboard_service());
        if let Some(service) = startup_service {
            let removed = cx
                .background_executor()
                .spawn(async move { service.cleanup_orphan_images() })
                .await;
            if let Ok(count) = removed
                && count > 0
            {
                tracing::info!(count, "[clipboard] cleaned orphan PNG cache files");
            }
        }

        while let Some(snapshot) = rx.recv().await {
            let (quitting, enabled, service) = cx.update(|app_cx| {
                let runtime = app_cx.global::<AppRuntime>();
                (
                    runtime.is_quitting(),
                    runtime.state().config().features().clipboard(),
                    runtime.clipboard_service(),
                )
            });
            if quitting {
                break;
            }
            if !enabled {
                continue;
            }
            let Some(service) = service else {
                tracing::warn!("[clipboard] update captured but clipboard store is unavailable");
                continue;
            };

            let payload = snapshot.payload;
            let source_app = snapshot.source_app;
            let result = cx
                .background_executor()
                .spawn(async move {
                    let item = match payload {
                        ClipboardPayload::Text(text) => NewClipboardItem::Text { text, source_app },
                        ClipboardPayload::Image {
                            png_bytes,
                            width,
                            height,
                        } => NewClipboardItem::Image {
                            png_bytes,
                            width,
                            height,
                            source_app,
                        },
                        ClipboardPayload::Dib(dib_bytes) => {
                            let converted = win_platform::convert_dib_to_png(&dib_bytes);
                            drop(dib_bytes);
                            match converted {
                                Ok((png_bytes, width, height)) => NewClipboardItem::Image {
                                    png_bytes,
                                    width,
                                    height,
                                    source_app,
                                },
                                Err(err) => {
                                    tracing::debug!(
                                        ?err,
                                        "[clipboard] failed to convert DIB to PNG"
                                    );
                                    return None;
                                }
                            }
                        }
                    };
                    Some(service.upsert(item))
                })
                .await;
            match result {
                Some(Ok(saved)) => {
                    tracing::debug!(
                        id = saved.id,
                        kind = ?saved.kind,
                        source_app = ?saved.source_app,
                        "[clipboard] archived clipboard entry"
                    );
                    let _ = event_bus.send_command(AppCommand::NotifyClipboardChanged);
                }
                Some(Err(err)) => {
                    tracing::warn!(?err, "[clipboard] failed to persist clipboard entry");
                }
                None => {}
            }
        }
    })
    .detach();
}
