use core_state::{AppCommand, EventBus};
use gpui_kit::{App, AsyncApp};
use win_platform::{DropTargetEvent, DropTargetReceiver};

use crate::state::AppRuntime;

/// Listens to Win32 OLE `IDropTarget` events from `notch_win`, performs zero-copy background
/// indexing into `BlackholeService`, and publishes UI feedback events through `EventBus`.
pub(crate) fn spawn_blackhole_loop(mut rx: DropTargetReceiver, event_bus: EventBus, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        let mut drag_active = false;
        while let Some(event) = rx.recv().await {
            let (quitting, enabled) = cx.update(|app_cx| {
                let runtime = app_cx.global::<AppRuntime>();
                (
                    runtime.is_quitting(),
                    runtime.state().config().features().blackhole(),
                )
            });
            if quitting {
                break;
            }
            if !enabled {
                if drag_active {
                    drag_active = false;
                    let _ = event_bus.send_command(AppCommand::SetBlackholeDragActive(false));
                }
                continue;
            }
            match event {
                DropTargetEvent::DragEnter | DropTargetEvent::DragOver => {
                    if !drag_active {
                        drag_active = true;
                        let _ = event_bus.send_command(AppCommand::SetBlackholeDragActive(true));
                    }
                }
                DropTargetEvent::DragLeave => {
                    if drag_active {
                        drag_active = false;
                        let _ = event_bus.send_command(AppCommand::SetBlackholeDragActive(false));
                    }
                }
                DropTargetEvent::Dropped(paths) => {
                    drag_active = false;
                    let _ = event_bus.send_command(AppCommand::SetBlackholeDragActive(false));
                    if paths.is_empty() {
                        continue;
                    }
                    let service =
                        cx.update(|app_cx| app_cx.global::<AppRuntime>().blackhole_service());
                    let Some(service) = service else {
                        tracing::warn!(
                            count = paths.len(),
                            "[blackhole] drop received but blackhole store is unavailable"
                        );
                        continue;
                    };
                    let result = cx
                        .background_executor()
                        .spawn(async move { service.ingest_paths(&paths) })
                        .await;
                    match result {
                        Ok(summary) if summary.total_processed > 0 => {
                            tracing::info!(
                                ingested = summary.total_processed,
                                inserted = summary.inserted,
                                updated = summary.updated,
                                total = summary.total_count,
                                "[blackhole] ingested dropped files"
                            );
                            let _ = event_bus.send_command(AppCommand::NotifyBlackholeIngested {
                                ingested_count: summary.total_processed,
                                total_count: summary.total_count,
                            });
                        }
                        Ok(_) => {
                            tracing::debug!("[blackhole] drop contained no indexable paths");
                        }
                        Err(err) => {
                            tracing::warn!(?err, "[blackhole] failed to ingest dropped paths");
                        }
                    }
                }
            }
        }
    })
    .detach();
}
