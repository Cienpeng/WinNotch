use std::path::PathBuf;
use std::time::Duration;

use core_state::AppCommand;
use gpui_kit::{AsyncApp, Context, Window};

use super::{BlackholeTabView, CopyFeedbackTarget};

const COPY_FEEDBACK_DURATION: Duration = Duration::from_millis(1500);

impl BlackholeTabView {
    pub(super) fn refresh_files(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        self._refresh_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.list_files() })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(files) => {
                    let count = files.len();
                    if let Some(id) = view.editing_tag_id
                        && !files.iter().any(|f| f.id == id)
                    {
                        view.editing_tag_id = None;
                    }
                    view.files = files;
                    let _ = view
                        .event_bus
                        .send_command(AppCommand::SyncBlackholeCount(count));
                    cx.notify();
                }
                Err(err) => tracing::warn!(?err, "[blackhole-ui] failed to refresh file list"),
            });
        }));
    }

    pub(super) fn begin_tag_edit(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let existing = self
            .files
            .iter()
            .find(|f| f.id == id)
            .and_then(|f| f.tag.clone())
            .unwrap_or_default();
        self.editing_tag_id = Some(id);
        self.pending_drag = None;
        self.tag_input.update(cx, |state, cx| {
            state.set_value(existing, window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }

    pub(super) fn cancel_tag_edit(&mut self, cx: &mut Context<Self>) {
        if self.editing_tag_id.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn save_tag_edit(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.editing_tag_id.take() else {
            return;
        };
        let raw = self.tag_input.read(cx).value().to_string();
        let trimmed = raw.trim();
        let normalized = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        if let Some(item) = self.files.iter_mut().find(|f| f.id == id) {
            item.tag = normalized.clone();
        }
        cx.notify();

        let Some(service) = self.service.clone() else {
            return;
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.set_item_tag(id, normalized) })
                .await;
            let _ = this.update(cx, |view, cx| {
                if let Err(err) = result {
                    tracing::warn!(?err, id, "[blackhole-ui] failed to persist item tag");
                }
                if view.sidebar_visible {
                    view.refresh_files(cx);
                }
            });
        })
        .detach();
    }

    fn sync_count_or_refresh(&mut self, remaining: usize, cx: &mut Context<Self>) {
        let changed = remaining != self.files.len();
        let _ = self
            .event_bus
            .send_command(AppCommand::SyncBlackholeCount(remaining));
        if !changed && self.sidebar_visible {
            self.refresh_files(cx);
        }
    }

    pub(super) fn remove_item(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.editing_tag_id == Some(id) {
            self.editing_tag_id = None;
        }
        let Some(service) = self.service.clone() else {
            return;
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.remove_file(id) })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(remaining) => view.sync_count_or_refresh(remaining, cx),
                Err(err) => tracing::warn!(?err, id, "[blackhole-ui] failed to remove entry"),
            });
        })
        .detach();
    }

    pub(super) fn prune_missing(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.prune_missing() })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok((removed, remaining)) if removed > 0 => {
                    view.sync_count_or_refresh(remaining, cx);
                }
                Ok(_) => {}
                Err(err) => tracing::warn!(?err, "[blackhole-ui] failed to prune missing entries"),
            });
        })
        .detach();
    }

    pub(super) fn clear_all(&mut self, cx: &mut Context<Self>) {
        self.editing_tag_id = None;
        let Some(service) = self.service.clone() else {
            return;
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.clear_all() })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(removed) => {
                    tracing::info!(removed, "[blackhole-ui] cleared blackhole index");
                    view.files.clear();
                    view.copied_feedback = None;
                    let _ = view
                        .event_bus
                        .send_command(AppCommand::SyncBlackholeCount(0));
                    cx.notify();
                }
                Err(err) => tracing::warn!(?err, "[blackhole-ui] failed to clear blackhole index"),
            });
        })
        .detach();
    }

    pub(super) fn copy_paths(
        &mut self,
        paths: Vec<PathBuf>,
        target: CopyFeedbackTarget,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { win_platform::copy_files_to_clipboard(&paths) })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(_) => {
                    view.copied_feedback = Some(target);
                    view._feedback_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
                        cx.background_executor().timer(COPY_FEEDBACK_DURATION).await;
                        let _ = this.update(cx, |v, cx| {
                            if v.copied_feedback == Some(target) {
                                v.copied_feedback = None;
                                cx.notify();
                            }
                        });
                    }));
                    cx.notify();
                }
                Err(err) => tracing::warn!(?err, "[blackhole-ui] failed to copy files"),
            });
        })
        .detach();
    }
}
