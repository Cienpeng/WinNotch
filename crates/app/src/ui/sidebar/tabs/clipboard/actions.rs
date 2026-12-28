use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use clipboard::ContentKind;
use core_state::AppCommand;
use gpui_kit::{AsyncApp, Context};

use super::ClipboardTabView;

const WRITEBACK_FEEDBACK_DELAY: Duration = Duration::from_millis(140);
const SEARCH_DEBOUNCE_DELAY: Duration = Duration::from_millis(80);

impl ClipboardTabView {
    pub(super) fn refresh_items_debounced(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let query = self.current_query();
        self._refresh_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            cx.background_executor().timer(SEARCH_DEBOUNCE_DELAY).await;
            let result = cx
                .background_executor()
                .spawn(async move { service.search_summaries(&query) })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(items) => {
                    let active_paths: HashSet<PathBuf> = items
                        .iter()
                        .filter_map(|item| item.image_path.clone())
                        .collect();
                    view.items = items;
                    view.thumbnails.prune_unused(&active_paths, cx);
                    view.thumbnails.ensure_loaded(&view.items, cx);
                    cx.notify();
                }
                Err(err) => {
                    tracing::warn!(?err, "[clipboard-ui] failed to query clipboard history");
                }
            });
        }));
    }

    pub(super) fn refresh_items(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let query = self.current_query();
        self._refresh_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.search_summaries(&query) })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(items) => {
                    let active_paths: HashSet<PathBuf> = items
                        .iter()
                        .filter_map(|item| item.image_path.clone())
                        .collect();
                    view.items = items;
                    view.thumbnails.prune_unused(&active_paths, cx);
                    view.thumbnails.ensure_loaded(&view.items, cx);
                    cx.notify();
                }
                Err(err) => {
                    tracing::warn!(?err, "[clipboard-ui] failed to query clipboard history");
                }
            });
        }));
    }

    pub(super) fn toggle_pin(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.toggle_pin(id) })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(_) => view.refresh_items(cx),
                Err(err) => tracing::warn!(?err, id, "[clipboard-ui] failed to toggle pin"),
            });
        })
        .detach();
    }

    pub(super) fn delete_item(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.delete(id) })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(_) => view.refresh_items(cx),
                Err(err) => tracing::warn!(?err, id, "[clipboard-ui] failed to delete entry"),
            });
        })
        .detach();
    }

    pub(super) fn clear_unpinned(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.clear_unpinned() })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(removed) => {
                    tracing::info!(removed, "[clipboard-ui] cleared unpinned clipboard history");
                    view.copied_item_id = None;
                    view.refresh_items(cx);
                }
                Err(err) => {
                    tracing::warn!(?err, "[clipboard-ui] failed to clear unpinned entries");
                }
            });
        })
        .detach();
    }

    pub(super) fn open_detail_by_id(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(item) = self.items.iter().find(|it| it.id == id).cloned() else {
            return;
        };
        if !item.is_text_truncated {
            if let Some(text) = item.text_content
                && let Err(err) = self
                    .event_bus
                    .send_command(AppCommand::OpenClipboardDetail(text))
            {
                tracing::warn!(?err, id, "[clipboard-ui] failed to open text detail window");
            }
            return;
        }
        let Some(service) = self.service.clone() else {
            return;
        };
        let event_bus = self.event_bus.clone();
        let fallback = item.text_content;
        cx.spawn(async move |_, cx: &mut AsyncApp| {
            let full = cx
                .background_executor()
                .spawn(async move { service.get_text(id) })
                .await
                .ok()
                .flatten()
                .or(fallback);
            if let Some(text) = full
                && let Err(err) = event_bus.send_command(AppCommand::OpenClipboardDetail(text))
            {
                tracing::warn!(?err, id, "[clipboard-ui] failed to open text detail window");
            }
        })
        .detach();
    }

    pub(super) fn select_item_by_id(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(item) = self.items.iter().find(|it| it.id == id).cloned() else {
            return;
        };
        let service = self.service.clone();
        let event_bus = self.event_bus.clone();
        self._writeback_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            let write_result = match item.kind {
                ContentKind::Image => {
                    let Some(path) = item.image_path else {
                        return;
                    };
                    let bytes = cx
                        .background_executor()
                        .spawn(async move { std::fs::read(&path) })
                        .await;
                    match bytes {
                        Ok(png) => match win_platform::write_image_to_clipboard_async(png) {
                            Ok(rx) => match rx.await {
                                Ok(res) => res,
                                Err(_) => return,
                            },
                            Err(err) => Err(err),
                        },
                        Err(err) => {
                            tracing::warn!(
                                ?err,
                                "[clipboard-ui] cached image missing for writeback"
                            );
                            return;
                        }
                    }
                }
                _ => {
                    let text = if item.is_text_truncated {
                        let Some(svc) = service else {
                            return;
                        };
                        match cx
                            .background_executor()
                            .spawn(async move { svc.get_text(id) })
                            .await
                        {
                            Ok(Some(full)) => full,
                            Ok(None) => return,
                            Err(err) => {
                                tracing::warn!(
                                    ?err,
                                    id,
                                    "[clipboard-ui] failed to load full text for writeback"
                                );
                                return;
                            }
                        }
                    } else {
                        let Some(text) = item.text_content else {
                            return;
                        };
                        text
                    };
                    match win_platform::write_text_to_clipboard_async(text) {
                        Ok(rx) => match rx.await {
                            Ok(res) => res,
                            Err(_) => return,
                        },
                        Err(err) => Err(err),
                    }
                }
            };

            if let Err(err) = write_result {
                tracing::warn!(
                    ?err,
                    id,
                    "[clipboard-ui] failed to write back clipboard entry"
                );
                return;
            }

            let _ = this.update(cx, |view, cx| {
                view.copied_item_id = Some(id);
                cx.notify();
            });
            cx.background_executor()
                .timer(WRITEBACK_FEEDBACK_DELAY)
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.copied_item_id == Some(id) {
                    view.copied_item_id = None;
                    cx.notify();
                }
            });
            let _ = event_bus.send_command(AppCommand::SetSidebarOpen(false));
        }));
    }
}
