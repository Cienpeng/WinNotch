use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use core_state::{AppCommand, StateEvent};
use gpui_kit::{App, AsyncApp, Context, SharedString};
use sticker_board::StickerSource;

use crate::state::AppRuntime;

use super::StickerBoardTabView;

const STATUS_TOAST_DURATION: Duration = Duration::from_millis(2000);

impl StickerBoardTabView {
    pub(super) fn sync_open_ids(&mut self, cx: &App) {
        let runtime = cx.global::<AppRuntime>();
        self.open_ids = self
            .items
            .iter()
            .filter(|item| runtime.is_sticker_open(&item.id))
            .map(|item| item.id.clone())
            .collect();
    }

    pub(super) fn refresh_items(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        self._refresh_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.list() })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(items) => {
                    let active_ids: HashSet<String> = items.iter().map(|i| i.id.clone()).collect();
                    view.items = items;
                    view.sync_open_ids(cx);
                    view.thumbnails.prune_unused(&active_ids, cx);
                    view.thumbnails.ensure_loaded(&view.items, cx);
                    cx.notify();
                }
                Err(err) => {
                    tracing::warn!(?err, "[sticker-board-ui] failed to list stickers");
                }
            });
        }));
    }

    pub(super) fn show_hint(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.status_hint = Some(message.into());
        cx.notify();
        self._hint_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            cx.background_executor().timer(STATUS_TOAST_DURATION).await;
            let _ = this.update(cx, |view, cx| {
                view.status_hint = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn import_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let Some(service) = self.service.clone() else {
            return;
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let (added, skipped) = cx
                .background_executor()
                .spawn(async move {
                    let mut added = 0usize;
                    let mut skipped = 0usize;
                    for path in paths {
                        match service.add_from_file(&path) {
                            Ok(Some(_)) => added += 1,
                            Ok(None) => {}
                            Err(_) => skipped += 1,
                        }
                    }
                    (added, skipped)
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                if added > 0 {
                    view.event_bus
                        .publish_event(StateEvent::StickerBoardChanged);
                } else if skipped > 0 {
                    view.show_hint("仅支持图片文件", cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn paste_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match win_platform::read_clipboard_image_png() {
                        Ok(Some((bytes, _, _))) => service
                            .add_from_clipboard_png(bytes)
                            .map(|opt| opt.is_some())
                            .map_err(|err| err.to_string()),
                        Ok(None) => Ok(false),
                        Err(err) => Err(err.to_string()),
                    }
                })
                .await;

            let _ = this.update(cx, |view, cx| match result {
                Ok(true) => {
                    view.event_bus
                        .publish_event(StateEvent::StickerBoardChanged);
                }
                Ok(false) => view.show_hint("剪贴板无图片", cx),
                Err(err) => {
                    tracing::warn!(%err, "[sticker-board-ui] failed to paste clipboard image");
                    view.show_hint("读取剪贴板失败", cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn toggle_sticker(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(item) = self.items.iter().find(|i| i.id == id) else {
            return;
        };
        if let StickerSource::FilePath(path) = &item.source
            && !path.is_file()
        {
            self.delete_sticker(id, cx);
            self.show_hint("原文件已失效", cx);
            return;
        }
        if let Err(err) = self
            .event_bus
            .send_command(AppCommand::ToggleStickerWindow(id))
        {
            tracing::warn!(?err, "[sticker-board-ui] failed to toggle sticker window");
        }
    }

    pub(super) fn delete_sticker(&mut self, id: String, cx: &mut Context<Self>) {
        let _ = self
            .event_bus
            .send_command(AppCommand::CloseStickerWindow(id.clone()));
        let Some(service) = self.service.clone() else {
            return;
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.delete(&id) })
                .await;
            let _ = this.update(cx, |view, _| match result {
                Ok(true) => {
                    view.event_bus
                        .publish_event(StateEvent::StickerBoardChanged);
                }
                Ok(false) => {}
                Err(err) => {
                    tracing::warn!(?err, "[sticker-board-ui] failed to remove sticker entry");
                }
            });
        })
        .detach();
    }

    pub(super) fn clear_all(&mut self, cx: &mut Context<Self>) {
        if self.items.is_empty() {
            return;
        }
        let _ = self
            .event_bus
            .send_command(AppCommand::CloseAllStickerWindows);
        let Some(service) = self.service.clone() else {
            return;
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.clear() })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(removed) => {
                    tracing::info!(removed, "[sticker-board-ui] cleared sticker board index");
                    view.items.clear();
                    view.open_ids.clear();
                    view.thumbnails.clear(None, cx);
                    view.status_hint = None;
                    view.event_bus
                        .publish_event(StateEvent::StickerBoardChanged);
                    cx.notify();
                }
                Err(err) => {
                    tracing::warn!(?err, "[sticker-board-ui] failed to clear sticker board");
                }
            });
        })
        .detach();
    }
}
