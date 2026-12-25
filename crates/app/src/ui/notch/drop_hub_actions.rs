use std::path::PathBuf;
use std::time::Instant;

use core_state::{AppCommand, NotchAvoidStage, StateEvent};
use gpui_kit::assets::IconName;
use gpui_kit::{
    AsyncApp, Context, Div, DragMoveEvent, ExternalPaths, InteractiveElement as _, Stateful,
};

use crate::state::AppRuntime;

use super::NotchView;
use super::drop_hub::{
    DROP_HUB_WATCHDOG_TIMEOUT, DropTarget, filter_supported_image_paths, has_any_drop_hub_feature,
    normalized_path_key,
};
use super::drop_hub_view::{SlotDragMoveHandler, SlotDropHandler};
use super::layout::send_command;

/// Pre-built drag-move and drop closures for the visible drop-hub slots.
#[derive(Default)]
pub(super) struct DropHubSlotHandlers {
    moves: Vec<(DropTarget, SlotDragMoveHandler)>,
    drops: Vec<(DropTarget, SlotDropHandler)>,
}

impl DropHubSlotHandlers {
    pub(super) fn take_move(&mut self, target: DropTarget) -> SlotDragMoveHandler {
        self.moves
            .iter()
            .position(|(t, _)| *t == target)
            .map(|idx| self.moves.remove(idx).1)
            .unwrap_or_else(|| Box::new(|_, _, _| {}))
    }

    pub(super) fn take_drop(&mut self, target: DropTarget) -> SlotDropHandler {
        self.drops
            .iter()
            .position(|(t, _)| *t == target)
            .map(|idx| self.drops.remove(idx).1)
            .unwrap_or_else(|| Box::new(|_, _, _| {}))
    }
}

impl NotchView {
    /// Attaches root-level `ExternalPaths` drag-move, exit, and fallback drop listeners.
    pub(super) fn attach_drop_hub_root_handlers(
        root: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        root.on_drag_move::<ExternalPaths>(cx.listener(
            |view, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                view.handle_root_drag_move(event, cx);
            },
        ))
        .on_file_drop_exit(cx.listener(|_, _, _, cx| {
            let entity = cx.entity();
            cx.defer(move |app_cx| {
                entity.update(app_cx, |view, cx| {
                    view.exit_drop_hub(cx);
                });
            });
        }))
        .on_drop::<ExternalPaths>(cx.listener(|_, _, _, cx| {
            let entity = cx.entity();
            cx.defer(move |app_cx| {
                entity.update(app_cx, |view, cx| {
                    view.exit_drop_hub(cx);
                });
            });
        }))
    }

    /// Pre-builds per-slot drag-move and drop closures for the currently visible drop targets.
    pub(super) fn build_drop_hub_slot_handlers(
        targets: &[DropTarget],
        cx: &mut Context<Self>,
    ) -> DropHubSlotHandlers {
        let mut moves = Vec::with_capacity(targets.len());
        let mut drops = Vec::with_capacity(targets.len());
        for &target in targets {
            moves.push((target, Self::slot_drag_move_handler(target, cx)));
            drops.push((target, Self::slot_drop_handler(target, cx)));
        }
        DropHubSlotHandlers { moves, drops }
    }

    /// Builds a slot-scoped `on_drag_move::<ExternalPaths>` listener.
    pub(super) fn slot_drag_move_handler(
        target: DropTarget,
        cx: &mut Context<Self>,
    ) -> SlotDragMoveHandler {
        Box::new(
            cx.listener(move |view, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                view.handle_slot_drag_move(target, event, cx);
            }),
        )
    }

    /// Builds a slot-scoped `on_drop::<ExternalPaths>` listener deferred outside GPUI's borrow.
    pub(super) fn slot_drop_handler(target: DropTarget, cx: &mut Context<Self>) -> SlotDropHandler {
        Box::new(cx.listener(move |_, paths: &ExternalPaths, _, cx| {
            cx.stop_propagation();
            let dropped = paths.paths().to_vec();
            let entity = cx.entity();
            cx.defer(move |app_cx| {
                entity.update(app_cx, |view, cx| {
                    view.handle_drop_on_target(target, dropped, cx);
                });
            });
        }))
    }

    /// Handles root-level `ExternalPaths` movement over `notch_win` to enter/maintain `DropHub`.
    pub(super) fn handle_root_drag_move(
        &mut self,
        event: &DragMoveEvent<ExternalPaths>,
        cx: &mut Context<Self>,
    ) {
        if win_platform::is_internal_drag_out_active()
            || !has_any_drop_hub_feature(self.config.features())
        {
            return;
        }
        let paths = event.drag(cx).paths().to_vec();
        let (became_active, visual_changed) = self.drop_hub.record_drag_move(&paths, cx);
        if became_active {
            send_command(&self.event_bus, AppCommand::SetBlackholeDragActive(true));
            self.pet.set_drag_active(true, cx);
        }
        if visual_changed {
            self.last_frame_at = Instant::now();
            cx.notify();
        }
    }

    /// Tracks which specific drop-hub capsule currently sits under the dragged pointer.
    pub(super) fn handle_slot_drag_move(
        &mut self,
        target: DropTarget,
        event: &DragMoveEvent<ExternalPaths>,
        cx: &mut Context<Self>,
    ) {
        if win_platform::is_internal_drag_out_active()
            || !has_any_drop_hub_feature(self.config.features())
        {
            return;
        }
        let inside = event.bounds.contains(&event.event.position);
        if self.drop_hub.update_slot_hover(target, inside) {
            cx.notify();
        }
    }

    /// Exits `DropHub` cleanly when a platform file drag leaves `notch_win` or cancels.
    pub(super) fn exit_drop_hub(&mut self, cx: &mut Context<Self>) {
        let had_state = self.drop_hub.clear_drag();
        send_command(&self.event_bus, AppCommand::SetBlackholeDragActive(false));
        if self.avoid_stage != NotchAvoidStage::DragWake {
            self.pet.set_drag_active(false, cx);
        }
        if had_state {
            self.last_frame_at = Instant::now();
            cx.notify();
        }
    }

    /// Anti-stuck heartbeat watchdog: collapses `DropHub` if drag events ceased and pointer left.
    pub(super) fn handle_drop_hub_watchdog_tick(&mut self, cx: &mut Context<Self>) {
        self.drop_hub.clear_watchdog_handle();
        if !self.drop_hub.drag_active() {
            return;
        }
        if let Some(last_move) = self.drop_hub.last_drag_move() {
            let elapsed = Instant::now().saturating_duration_since(last_move);
            if elapsed < DROP_HUB_WATCHDOG_TIMEOUT {
                self.drop_hub
                    .arm_watchdog(DROP_HUB_WATCHDOG_TIMEOUT - elapsed, cx);
                return;
            }
        }
        let pointer_still_dragging_inside = cx.has_active_drag()
            && win_platform::query_pointer_snapshot()
                .ok()
                .is_some_and(|snapshot| {
                    if !snapshot.left_button_down {
                        return false;
                    }
                    let runtime = cx.global::<AppRuntime>();
                    runtime
                        .notch_hit_rect()
                        .or_else(|| runtime.notch_window_rect())
                        .is_some_and(|rect| {
                            rect.inflate(16, 16)
                                .contains(snapshot.cursor.x, snapshot.cursor.y)
                        })
                });
        if pointer_still_dragging_inside {
            self.drop_hub.arm_watchdog(DROP_HUB_WATCHDOG_TIMEOUT, cx);
        } else {
            self.exit_drop_hub(cx);
        }
    }

    pub(super) fn clear_drop_hub_toast(&mut self) {
        self.drop_hub.clear_toast();
        self.last_frame_at = Instant::now();
    }

    /// Executes the drop action for a specific slot (invoked via `cx.defer` from `on_drop`).
    pub(super) fn handle_drop_on_target(
        &mut self,
        target: DropTarget,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.exit_drop_hub(cx);
        if win_platform::is_internal_drag_out_active() || paths.is_empty() {
            return;
        }
        match target {
            DropTarget::Blackhole => {
                if self.config.features().blackhole() {
                    self.execute_blackhole_drop(paths, cx);
                }
            }
            DropTarget::FileLock => {
                if self.config.features().file_lock() {
                    send_command(&self.event_bus, AppCommand::InspectFileLocks(paths));
                }
            }
            DropTarget::StickerBoard => {
                if self.config.features().sticker_board() {
                    self.execute_sticker_board_drop(paths, cx);
                }
            }
        }
    }

    fn execute_blackhole_drop(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(service) = cx.global::<AppRuntime>().blackhole_service() else {
            tracing::warn!(
                count = paths.len(),
                "[drop-hub] blackhole service unavailable"
            );
            return;
        };
        let event_bus = self.event_bus.clone();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.ingest_paths(&paths) })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(summary) if summary.total_processed > 0 => {
                    tracing::info!(
                        ingested = summary.total_processed,
                        total = summary.total_count,
                        "[drop-hub] ingested files into blackhole"
                    );
                    send_command(
                        &event_bus,
                        AppCommand::NotifyBlackholeIngested {
                            ingested_count: summary.total_processed,
                            total_count: summary.total_count,
                        },
                    );
                    view.drop_hub.show_toast(
                        IconName::Inbox,
                        format!("已暂存 {} 项", summary.total_processed),
                        false,
                        cx,
                    );
                    view.last_frame_at = Instant::now();
                    cx.notify();
                }
                Ok(_) => {
                    tracing::debug!(
                        "[drop-hub] dropped paths contained no indexable blackhole items"
                    );
                }
                Err(err) => {
                    tracing::warn!(
                        ?err,
                        "[drop-hub] failed to ingest dropped paths into blackhole"
                    );
                    view.drop_hub
                        .show_toast(IconName::TriangleAlert, "暂存失败", true, cx);
                    view.last_frame_at = Instant::now();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn execute_sticker_board_drop(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let images = filter_supported_image_paths(&paths);
        if images.is_empty() {
            self.drop_hub
                .show_toast(IconName::Images, "仅支持图片", true, cx);
            self.last_frame_at = Instant::now();
            cx.notify();
            return;
        }
        let Some(service) = cx.global::<AppRuntime>().sticker_board_service() else {
            tracing::warn!("[drop-hub] sticker board service unavailable");
            return;
        };
        let event_bus = self.event_bus.clone();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let (first_id, added_any) = cx
                .background_executor()
                .spawn(async move {
                    let mut first_id: Option<String> = None;
                    let mut added_any = false;
                    let mut first_existing_key: Option<String> = None;

                    for path in images {
                        match service.add_from_file(&path) {
                            Ok(Some(item)) => {
                                added_any = true;
                                if first_id.is_none() {
                                    first_id = Some(item.id);
                                }
                            }
                            Ok(None) => {
                                if first_id.is_none() && first_existing_key.is_none() {
                                    first_existing_key = Some(normalized_path_key(&path));
                                }
                            }
                            Err(err) => {
                                tracing::debug!(
                                    ?err,
                                    ?path,
                                    "[drop-hub] skipped invalid sticker image"
                                );
                            }
                        }
                    }

                    if first_id.is_none()
                        && let Some(target_key) = first_existing_key
                        && let Ok(items) = service.list()
                    {
                        first_id = items.into_iter().find_map(|item| {
                            let matched = item
                                .file_path()
                                .is_some_and(|p| normalized_path_key(p) == target_key);
                            matched.then_some(item.id)
                        });
                    }
                    (first_id, added_any)
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                if added_any {
                    event_bus.publish_event(StateEvent::StickerBoardChanged);
                }
                if let Some(id) = first_id {
                    send_command(&event_bus, AppCommand::OpenStickerWindow(id));
                } else {
                    view.drop_hub
                        .show_toast(IconName::Images, "仅支持图片", true, cx);
                    view.last_frame_at = Instant::now();
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
