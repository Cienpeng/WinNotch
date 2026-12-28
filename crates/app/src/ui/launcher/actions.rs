use std::time::Duration;

use core_state::AppCommand;
use gpui_kit::{AsyncApp, Context, Window, point, px};
use launcher::{ActionKind, ResultKind, SearchTab, SystemCommand};
use win_platform::PlatformSystemAction;

use super::LauncherView;
use super::result_list::logical_to_visual_index;
use super::search::LOAD_MORE_THRESHOLD_ITEMS;

const COPY_HIDE_DELAY: Duration = Duration::from_millis(140);
const TOAST_DURATION: Duration = Duration::from_millis(1500);

impl LauncherView {
    pub(super) fn select_tab(&mut self, tab: SearchTab, cx: &mut Context<Self>) {
        if self.query.trim().is_empty() || self.active_tab == tab {
            return;
        }
        self.active_tab = tab;
        self.selected_index = 0;
        self.user_selected_list = false;
        self.rebuild_aggregated_results();
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        if tab == SearchTab::Files
            && self.file_hits.len() <= LOAD_MORE_THRESHOLD_ITEMS
            && self.file_hits.len() < self.file_total_count
        {
            self.maybe_load_more_files(cx);
        }
        cx.notify();
    }

    pub(super) fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.query.trim().is_empty() {
            return;
        }
        let len = self.results.len();
        if len == 0 {
            return;
        }
        let prev = self.selected_index;
        let next = (prev as isize + delta).rem_euclid(len as isize) as usize;
        self.user_selected_list = true;
        self.selected_index = next;

        // Nearest edge-triggered scrolling with exact wrap-around handling and heading offset.
        if (delta > 0 && prev + 1 == len && len > 1) || next == 0 {
            self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        } else if delta < 0 && prev == 0 && len > 1 {
            self.scroll_handle.scroll_to_bottom();
        } else {
            let visual_idx = logical_to_visual_index(self.active_tab, &self.results, next);
            self.scroll_handle.scroll_to_item(visual_idx);
        }

        if self.active_tab == SearchTab::Files
            && len.saturating_sub(next + 1) <= LOAD_MORE_THRESHOLD_ITEMS
        {
            self.maybe_load_more_files(cx);
        }
        cx.notify();
    }

    pub(super) fn confirm_primary(&mut self, cx: &mut Context<Self>) {
        if self.query.trim().is_empty() {
            return;
        }
        if let Some(calc) = self.calc_result.clone()
            && !self.user_selected_list
        {
            self.copy_text_and_hide(calc.formatted().to_owned(), "已复制计算结果", cx);
            return;
        }
        self.activate_index(self.selected_index, cx);
    }

    pub(super) fn activate_index(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(item) = self.results.get(idx).cloned() else {
            return;
        };
        match item.action {
            ActionKind::LaunchApp(path) | ActionKind::OpenFile(path) => {
                if let Err(err) = win_platform::launch_path(&path) {
                    tracing::warn!(?err, ?path, "[launcher] launch_path failed");
                }
                self.request_close();
            }
            ActionKind::WriteClipboardText(text) => {
                if text.is_empty()
                    && let Some(clip_id) = item.meta.clipboard_id
                    && let Some(svc) = self.clipboard_service.clone()
                {
                    let bus = self.event_bus.clone();
                    self.show_toast("已写入剪贴板", cx);
                    cx.spawn(async move |_, cx: &mut AsyncApp| {
                        let full = cx
                            .background_executor()
                            .spawn(async move { svc.get_text(clip_id) })
                            .await
                            .ok()
                            .flatten();
                        if let Some(full_text) = full
                            && let Ok(rx) = win_platform::write_text_to_clipboard_async(full_text)
                        {
                            let _ = rx.await;
                        }
                        cx.background_executor().timer(COPY_HIDE_DELAY).await;
                        let _ = bus.send_command(AppCommand::SetLauncherOpen(false));
                    })
                    .detach();
                } else {
                    self.copy_text_and_hide(text, "已写入剪贴板", cx);
                }
            }
            ActionKind::WriteClipboardImage(path) => {
                let bus = self.event_bus.clone();
                self.show_toast("已写入剪贴板", cx);
                cx.spawn(async move |_, cx: &mut AsyncApp| {
                    let bytes = cx
                        .background_executor()
                        .spawn(async move { std::fs::read(&path) })
                        .await;
                    if let Ok(png) = bytes
                        && let Ok(rx) = win_platform::write_image_to_clipboard_async(png)
                    {
                        let _ = rx.await;
                    }
                    cx.background_executor().timer(COPY_HIDE_DELAY).await;
                    let _ = bus.send_command(AppCommand::SetLauncherOpen(false));
                })
                .detach();
            }
            ActionKind::RunSystem(SystemCommand::RefreshAppIndex) => {
                let service = self.launcher_service.clone();
                self.show_toast("正在刷新应用索引…", cx);
                cx.spawn(async move |this, cx: &mut AsyncApp| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { service.refresh_app_index() })
                        .await;
                    let _ = this.update(cx, |view, cx| match res {
                        Ok(count) => {
                            view.show_toast(&format!("已刷新 {count} 个应用"), cx);
                            view.request_id = view.request_id.wrapping_add(1);
                            view.run_search(cx);
                        }
                        Err(err) => {
                            tracing::warn!(?err, "[launcher] refresh app index failed");
                            view.show_toast("刷新应用索引失败", cx);
                        }
                    });
                })
                .detach();
            }
            ActionKind::RunSystem(SystemCommand::UnpinAllWindows) => {
                if let Err(err) = self.event_bus.send_command(AppCommand::UnpinAllWindows) {
                    tracing::warn!(?err, "[launcher] failed to dispatch UnpinAllWindows");
                }
                self.request_close();
            }
            ActionKind::RunSystem(SystemCommand::OpenWinNotchSettings) => {
                if let Err(err) = self.event_bus.send_command(AppCommand::OpenSettings) {
                    tracing::warn!(?err, "[launcher] failed to dispatch OpenSettings");
                }
                self.request_close();
            }
            ActionKind::RunSystem(cmd) => {
                let action = match cmd {
                    SystemCommand::LockScreen => PlatformSystemAction::LockScreen,
                    SystemCommand::Sleep => PlatformSystemAction::Sleep,
                    SystemCommand::OpenSettings => PlatformSystemAction::OpenSettings,
                    SystemCommand::OpenTaskManager => PlatformSystemAction::OpenTaskManager,
                    SystemCommand::OpenTerminal => PlatformSystemAction::OpenTerminal,
                    SystemCommand::EmptyRecycleBin => PlatformSystemAction::EmptyRecycleBin,
                    SystemCommand::RefreshAppIndex
                    | SystemCommand::UnpinAllWindows
                    | SystemCommand::OpenWinNotchSettings => return,
                };
                if let Err(err) = win_platform::run_system_command(action) {
                    tracing::warn!(?err, ?cmd, "[launcher] run_system_command failed");
                }
                self.request_close();
            }
        }
    }

    pub(super) fn reveal_selected(&mut self) {
        if self.query.trim().is_empty() {
            return;
        }
        let Some(path) = self
            .results
            .get(self.selected_index)
            .and_then(|item| item.path.clone())
        else {
            return;
        };
        if let Err(err) = win_platform::reveal_in_explorer(&path) {
            tracing::warn!(?err, ?path, "[launcher] reveal_in_explorer failed");
        }
        self.request_close();
    }

    pub(super) fn stash_to_blackhole(&mut self, cx: &mut Context<Self>) {
        if !self.features.blackhole() || self.query.trim().is_empty() {
            return;
        }
        let Some(item) = self.results.get(self.selected_index) else {
            return;
        };
        if item.kind != ResultKind::File {
            return;
        }
        let Some(path) = item.path.clone() else {
            return;
        };
        let Some(service) = self.blackhole_service.clone() else {
            return;
        };
        let bus = self.event_bus.clone();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let res = cx
                .background_executor()
                .spawn(async move { service.ingest_paths(&[path]) })
                .await;
            match res {
                Ok(summary) if summary.total_processed > 0 => {
                    let _ = bus.send_command(AppCommand::NotifyBlackholeIngested {
                        ingested_count: summary.total_processed,
                        total_count: summary.total_count,
                    });
                    let _ = this.update(cx, |view, cx| {
                        view.show_toast("已吸入文件黑洞", cx);
                    });
                }
                Ok(_) => {}
                Err(err) => tracing::warn!(?err, "[launcher] failed to stash file to blackhole"),
            }
        })
        .detach();
    }

    fn copy_text_and_hide(&mut self, text: String, toast: &str, cx: &mut Context<Self>) {
        let bus = self.event_bus.clone();
        self.show_toast(toast, cx);
        cx.spawn(async move |_, cx: &mut AsyncApp| {
            if let Ok(rx) = win_platform::write_text_to_clipboard_async(text) {
                let _ = rx.await;
            }
            cx.background_executor().timer(COPY_HIDE_DELAY).await;
            let _ = bus.send_command(AppCommand::SetLauncherOpen(false));
        })
        .detach();
    }

    pub(super) fn show_toast(&mut self, msg: &str, cx: &mut Context<Self>) {
        self.toast_message = Some(msg.to_owned());
        cx.notify();
        self._toast_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            cx.background_executor().timer(TOAST_DURATION).await;
            let _ = this.update(cx, |view, cx| {
                view.toast_message = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn focus_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.query_input.update(cx, |input, cx| {
            input.focus(window, cx);
        });
    }
}
