use std::collections::HashSet;
use std::time::Duration;

use blackhole::format_file_size;
use clipboard::{ClipboardItem, ClipboardQuery, ContentKind};
use core_state::AppCommand;
use gpui_kit::{AsyncApp, Context, point, px};
use launcher::{
    ActionKind, ResultKind, ResultMeta, SearchResult, SearchTab, SourceBuckets, TAB_LIMIT_DEFAULT,
    TAB_LIMIT_FILES,
};
use win_platform::{EverythingHit, EverythingStatus};

use super::LauncherView;

const EVERYTHING_DEBOUNCE: Duration = Duration::from_millis(40);
const CLIPBOARD_SEARCH_DEBOUNCE: Duration = Duration::from_millis(70);
pub(super) const LOAD_MORE_THRESHOLD_ITEMS: usize = 5;
const LOAD_MORE_THRESHOLD_PX: f32 = 220.0;
pub(super) const MAX_FILE_RESULTS: usize = 300;

impl LauncherView {
    pub(super) fn on_query_changed(&mut self, query: String, cx: &mut Context<Self>) {
        self.query = query;
        self.request_id = self.request_id.wrapping_add(1);
        self.selected_index = 0;
        self.user_selected_list = false;
        self.file_total_count = 0;
        self.file_loading_more = false;
        self._file_more_task = None;
        self.file_hits.clear();
        self.clipboard_hits.clear();
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));

        let has_query = !self.query.trim().is_empty();
        if has_query != self.is_expanded {
            self.is_expanded = has_query;
            if let Err(err) = self
                .event_bus
                .send_command(AppCommand::SetLauncherExpanded(has_query))
            {
                tracing::warn!(?err, "[launcher] failed to dispatch SetLauncherExpanded");
            }
        }

        if !has_query {
            self._file_task = None;
            self._clipboard_task = None;
            self.calc_result = None;
            self.app_hits.clear();
            self.file_hits.clear();
            self.clipboard_hits.clear();
            self.system_hits.clear();
            self.results.clear();
            self.group_counts.clear();
            self.active_tab = SearchTab::All;
            cx.notify();
            return;
        }

        self.run_search(cx);
    }

    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {
        let req_id = self.request_id;
        let query = self.query.clone();
        let trimmed = query.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }

        // 0ms synchronous sources: math calc, cached Start Menu apps, built-in system commands.
        self.calc_result = self.launcher_service.evaluate_calc(&trimmed);
        self.app_hits = self
            .launcher_service
            .search_apps(&trimmed, TAB_LIMIT_DEFAULT);
        self.icon_cache.ensure_loaded(&self.app_hits, cx);
        self.system_hits = self
            .launcher_service
            .search_system(&trimmed, TAB_LIMIT_DEFAULT);
        if self.everything_client.is_none() {
            self.everything_available = false;
        }
        self.rebuild_aggregated_results();
        cx.notify();

        // Debounced background query: local SQLite FTS5 clipboard history.
        if !self.features.clipboard() {
            self._clipboard_task = None;
            if !self.clipboard_hits.is_empty() {
                self.clipboard_hits.clear();
                self.rebuild_aggregated_results();
                cx.notify();
            }
        } else if let Some(clipboard_service) = self.clipboard_service.clone() {
            let cb_query = ClipboardQuery::new()
                .with_keyword(trimmed.clone())
                .with_limit(TAB_LIMIT_DEFAULT);
            self._clipboard_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
                cx.background_executor()
                    .timer(CLIPBOARD_SEARCH_DEBOUNCE)
                    .await;
                let still_current = this
                    .read_with(cx, |view, _| view.request_id == req_id)
                    .unwrap_or(false);
                if !still_current {
                    return;
                }
                let res = cx
                    .background_executor()
                    .spawn(async move { clipboard_service.search_summaries(&cb_query) })
                    .await;
                let hits: Vec<SearchResult> = match res {
                    Ok(items) => items.into_iter().map(clipboard_to_result).collect(),
                    Err(err) => {
                        tracing::warn!(?err, "[launcher] clipboard search failed");
                        Vec::new()
                    }
                };
                let _ = this.update(cx, |view, cx| {
                    if view.request_id != req_id {
                        return;
                    }
                    view.clipboard_hits = hits;
                    view.rebuild_aggregated_results();
                    cx.notify();
                });
            }));
        }

        // 40ms debounced Everything IPC page-0 search (offset=0, page_size=60).
        if let Some(client) = self.everything_client.clone() {
            self._file_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
                cx.background_executor().timer(EVERYTHING_DEBOUNCE).await;
                let still_current = this
                    .read_with(cx, |view, _| view.request_id == req_id)
                    .unwrap_or(false);
                if !still_current {
                    return;
                }
                let status_res = client.search_page(trimmed, 0, TAB_LIMIT_FILES as u32).await;
                let _ = this.update(cx, |view, cx| {
                    if view.request_id != req_id {
                        return;
                    }
                    match status_res {
                        Ok(EverythingStatus::Available { hits, total_count }) => {
                            view.everything_available = true;
                            view.file_total_count = (total_count as usize).max(hits.len());
                            view.file_hits = hits.into_iter().map(everything_to_result).collect();
                        }
                        Ok(EverythingStatus::Unavailable) => {
                            view.everything_available = false;
                            view.file_total_count = 0;
                            view.file_hits.clear();
                        }
                        Err(err) => {
                            tracing::warn!(?err, "[launcher] Everything search failed");
                            view.file_total_count = 0;
                            view.file_hits.clear();
                        }
                    }
                    view.rebuild_aggregated_results();
                    cx.notify();
                });
            }));
        }
    }

    pub(super) fn on_list_scroll(&mut self, cx: &mut Context<Self>) {
        if self.active_tab != SearchTab::Files || self.results.is_empty() {
            return;
        }
        let bottom_item = self.scroll_handle.bottom_item();
        let max_y = self.scroll_handle.max_offset().y;
        let cur_y = -self.scroll_handle.offset().y;
        let near_by_items =
            self.results.len().saturating_sub(bottom_item + 1) <= LOAD_MORE_THRESHOLD_ITEMS;
        let near_by_px = max_y > px(0.0) && cur_y + px(LOAD_MORE_THRESHOLD_PX) >= max_y;
        if near_by_items || near_by_px {
            self.maybe_load_more_files(cx);
        }
    }

    pub(super) fn maybe_load_more_files(&mut self, cx: &mut Context<Self>) {
        if self.active_tab != SearchTab::Files
            || !self.everything_available
            || self.file_loading_more
            || self.file_hits.len() >= self.file_total_count
            || self.file_hits.len() >= MAX_FILE_RESULTS
        {
            return;
        }
        let trimmed = self.query.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }
        let Some(client) = self.everything_client.clone() else {
            return;
        };

        let req_id = self.request_id;
        let offset = self.file_hits.len() as u32;
        self.file_loading_more = true;
        cx.notify();

        self._file_more_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            let status_res = client
                .search_page(trimmed, offset, TAB_LIMIT_FILES as u32)
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.request_id != req_id {
                    return;
                }
                view.file_loading_more = false;
                match status_res {
                    Ok(EverythingStatus::Available { hits, total_count }) => {
                        if hits.is_empty() {
                            view.file_total_count = view.file_hits.len();
                        } else {
                            let new_items: Vec<SearchResult> = {
                                let existing_ids: HashSet<&str> =
                                    view.file_hits.iter().map(|r| r.id.as_str()).collect();
                                let mut seen_new: HashSet<String> = HashSet::new();
                                hits.into_iter()
                                    .map(everything_to_result)
                                    .filter(|item| {
                                        !existing_ids.contains(item.id.as_str())
                                            && seen_new.insert(item.id.clone())
                                    })
                                    .collect()
                            };
                            view.file_hits.extend(new_items);
                            view.file_total_count =
                                (total_count as usize).max(view.file_hits.len());
                        }
                        view.rebuild_aggregated_results();
                    }
                    Ok(EverythingStatus::Unavailable) | Err(_) => {
                        // Keep existing loaded page intact; user can scroll again to retry.
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn rebuild_aggregated_results(&mut self) {
        let view = self.launcher_service.aggregate_with_counts(
            self.active_tab,
            SourceBuckets {
                apps: &self.app_hits,
                files: &self.file_hits,
                clipboard: &self.clipboard_hits,
                system: &self.system_hits,
                file_total: Some(self.file_total_count),
            },
        );
        self.results = view.items;
        self.group_counts = view.groups;
        if self.selected_index >= self.results.len() {
            self.selected_index = 0;
        }
    }
}

fn everything_to_result(hit: EverythingHit) -> SearchResult {
    let subtitle = match (hit.is_dir, hit.size) {
        (true, _) => format!("{} · 文件夹", hit.dir.display()),
        (false, Some(sz)) => format!("{} · {}", hit.dir.display(), format_file_size(sz)),
        (false, None) => hit.dir.to_string_lossy().into_owned(),
    };
    SearchResult {
        id: format!("file:{}", hit.path.to_string_lossy().to_lowercase()),
        kind: ResultKind::File,
        action: ActionKind::OpenFile(hit.path.clone()),
        title: hit.name,
        subtitle,
        path: Some(hit.path),
        score: 0,
        meta: ResultMeta {
            file_size: hit.size,
            modified_unix_secs: hit.modified_unix_secs,
            is_dir: hit.is_dir,
            ..Default::default()
        },
    }
}

fn clipboard_to_result(item: ClipboardItem) -> SearchResult {
    let rel_time = item.formatted_updated_time();
    let app = item.source_app.as_deref().unwrap_or("剪贴板");
    let (title, action, subtitle) = match item.kind {
        ContentKind::Image => {
            let res = item.resolution_label().unwrap_or_else(|| "图片".to_owned());
            let action = item.image_path.clone().map_or_else(
                || ActionKind::WriteClipboardText(String::new()),
                ActionKind::WriteClipboardImage,
            );
            (format!("图片 {res}"), action, format!("{app} · {rel_time}"))
        }
        _ => {
            let preview = item.preview_text(1, 80).replace('\n', " ");
            let text = if item.is_text_truncated {
                String::new()
            } else {
                item.text_content.unwrap_or_default()
            };
            (
                preview,
                ActionKind::WriteClipboardText(text),
                format!("{} · {app} · {rel_time}", item.kind.label()),
            )
        }
    };
    SearchResult {
        id: format!("clip:{}", item.id),
        kind: ResultKind::Clipboard,
        action,
        title,
        subtitle,
        path: None,
        score: 0,
        meta: ResultMeta {
            clipboard_id: Some(item.id),
            clipboard_kind: Some(item.kind.as_str().to_owned()),
            color_rgba: item.color_rgba,
            source_app: item.source_app,
            ..Default::default()
        },
    }
}
