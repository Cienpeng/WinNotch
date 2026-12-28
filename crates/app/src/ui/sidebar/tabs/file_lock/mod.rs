mod card;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use core_state::{EventBus, EventRecvError, StateEvent};
use file_lock::{DEFAULT_MAX_FILES, expand_targets, format_target_summary, format_targets_tooltip};
use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::{
    AsyncApp, Context, ExternalPaths, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    Window, div, px,
};
use win_platform::{LockingProcess, TerminateError};

use crate::state::AppRuntime;
use crate::theme::sticky_note_accent;
use card::render_process_card;

enum ScanState {
    Idle,
    Scanning,
    Done(Vec<LockingProcess>),
    Error(SharedString),
}

/// Interactive File Lock Detective (`锁死侦探`) tab inside `sidebar_win`.
pub(in crate::ui::sidebar) struct FileLockTabView {
    targets: Vec<PathBuf>,
    truncated: bool,
    scan_state: ScanState,
    pid_errors: HashMap<u32, TerminateError>,
    terminating_pids: HashSet<u32>,
    scan_generation: u64,
    _event_task: Task<()>,
    _scan_task: Option<Task<()>>,
}

impl FileLockTabView {
    /// Initializes an empty `FileLockTabView` waiting for dropped files or folders.
    pub(in crate::ui::sidebar) fn new(cx: &mut Context<Self>) -> Self {
        let event_bus = cx.global::<AppRuntime>().event_bus();
        let event_task = Self::spawn_event_listener(&event_bus, cx);
        Self {
            targets: Vec::new(),
            truncated: false,
            scan_state: ScanState::Idle,
            pid_errors: HashMap::new(),
            terminating_pids: HashSet::new(),
            scan_generation: 0,
            _event_task: event_task,
            _scan_task: None,
        }
    }

    fn spawn_event_listener(event_bus: &EventBus, cx: &mut Context<Self>) -> Task<()> {
        let mut rx = event_bus.subscribe();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            loop {
                match rx.recv().await {
                    Ok(StateEvent::ConfigChanged(cfg)) => {
                        if this
                            .update(cx, |view, cx| {
                                if !cfg.features().file_lock() {
                                    view.scan_generation = view.scan_generation.wrapping_add(1);
                                    view._scan_task = None;
                                    view.terminating_pids.clear();
                                    if matches!(view.scan_state, ScanState::Scanning) {
                                        view.scan_state = ScanState::Idle;
                                    }
                                    cx.notify();
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(EventRecvError::Lagged(skipped)) => {
                        tracing::warn!(skipped, "[file-lock-ui] EventBus lagged; resyncing");
                        if this
                            .update(cx, |view, cx| {
                                if !cx.global::<AppRuntime>().state().config().features().file_lock()
                                {
                                    view.scan_generation = view.scan_generation.wrapping_add(1);
                                    view._scan_task = None;
                                    view.terminating_pids.clear();
                                    if matches!(view.scan_state, ScanState::Scanning) {
                                        view.scan_state = ScanState::Idle;
                                    }
                                    cx.notify();
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(StateEvent::QuitRequested) | Err(EventRecvError::Closed) => break,
                    Ok(_) => {}
                }
            }
        })
    }

    pub(in crate::ui::sidebar) fn set_targets(
        &mut self,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        self.targets = paths;
        self.truncated = false;
        self.pid_errors.clear();
        self.terminating_pids.clear();
        self.start_scan(cx);
    }

    fn clear_targets(&mut self, cx: &mut Context<Self>) {
        self.scan_generation = self.scan_generation.wrapping_add(1);
        self._scan_task = None;
        self.targets.clear();
        self.truncated = false;
        self.scan_state = ScanState::Idle;
        self.pid_errors.clear();
        self.terminating_pids.clear();
        cx.notify();
    }

    fn start_scan(&mut self, cx: &mut Context<Self>) {
        if self.targets.is_empty() {
            self.scan_state = ScanState::Idle;
            cx.notify();
            return;
        }
        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        let targets = self.targets.clone();
        self.scan_state = ScanState::Scanning;
        self.pid_errors.clear();
        cx.notify();

        self._scan_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let expanded = expand_targets(&targets);
                    let result = if expanded.files.is_empty() {
                        Ok(Vec::new())
                    } else {
                        win_platform::find_locking_processes(&expanded.files)
                    };
                    (expanded.truncated, result)
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                if view.scan_generation != generation {
                    return;
                }
                let (truncated, result) = outcome;
                view.truncated = truncated;
                view.scan_state = match result {
                    Ok(processes) => ScanState::Done(processes),
                    Err(err) => {
                        tracing::warn!(%err, "[file-lock-ui] Restart Manager scan failed");
                        ScanState::Error(SharedString::from(err))
                    }
                };
                cx.notify();
            });
        }));
    }

    fn terminate_pid(&mut self, pid: u32, cx: &mut Context<Self>) {
        if !self.terminating_pids.insert(pid) {
            return;
        }
        let generation = self.scan_generation;
        self.pid_errors.remove(&pid);
        cx.notify();

        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { win_platform::terminate_process(pid) })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.scan_generation != generation {
                    return;
                }
                view.terminating_pids.remove(&pid);
                match result {
                    Ok(()) => {
                        // Automatically re-scan to confirm the file lock is released.
                        view.start_scan(cx);
                    }
                    Err(err) => {
                        tracing::warn!(?err, pid, "[file-lock-ui] failed to terminate process");
                        view.pid_errors.insert(pid, err);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn render_drop_zone(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let is_dark = cx.theme().is_dark();
        let accent = sticky_note_accent(is_dark);
        let card_bg = if is_dark {
            cx.theme().secondary.opacity(0.72)
        } else {
            cx.theme().background
        };
        let border = cx.theme().border.opacity(0.85);
        let muted = cx.theme().muted_foreground;

        v_flex()
            .id("fl-drop-zone")
            .w_full()
            .flex_1()
            .min_h(px(160.0))
            .rounded(px(12.0))
            .border_1()
            .border_dashed()
            .border_color(border)
            .bg(card_bg)
            .items_center()
            .justify_center()
            .gap_2p5()
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                style
                    .border_color(accent)
                    .bg(accent.opacity(if is_dark { 0.14 } else { 0.08 }))
            })
            .on_drop::<ExternalPaths>(cx.listener(|_, paths: &ExternalPaths, _, cx| {
                let dropped: Vec<PathBuf> = paths.paths().to_vec();
                let entity = cx.entity();
                cx.defer(move |app_cx| {
                    entity.update(app_cx, |view, cx| {
                        view.set_targets(dropped, cx);
                    });
                });
            }))
            .child(
                div()
                    .w(px(40.0))
                    .h(px(40.0))
                    .rounded(cx.theme().radius_lg)
                    .bg(cx
                        .theme()
                        .secondary
                        .opacity(if is_dark { 0.8 } else { 0.7 }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(IconName::FileLock).size_5().text_color(muted)),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(muted)
                    .child("拖入文件或文件夹"),
            )
    }

    fn render_target_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let is_dark = cx.theme().is_dark();
        let accent = sticky_note_accent(is_dark);
        let card_bg = if is_dark {
            cx.theme().secondary.opacity(0.72)
        } else {
            cx.theme().background
        };
        let border = cx.theme().border.opacity(0.75);
        let fg = cx.theme().foreground.opacity(0.88);
        let muted = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let scanning = matches!(self.scan_state, ScanState::Scanning);
        let summary = format_target_summary(&self.targets);
        let tooltip_text = SharedString::from(format_targets_tooltip(&self.targets));

        let mut refresh_btn = div()
            .id("fl-refresh")
            .w(px(24.0))
            .h(px(24.0))
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(if scanning {
                muted.opacity(0.35)
            } else {
                muted.opacity(0.85)
            })
            .child(Icon::new(IconName::RefreshCw).size(px(13.0)));
        if !scanning {
            refresh_btn = refresh_btn
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(accent.opacity(if is_dark { 0.20 } else { 0.12 }))
                        .text_color(accent)
                })
                .active(move |s| s.bg(accent.opacity(if is_dark { 0.28 } else { 0.18 })))
                .tooltip(|window, cx| Tooltip::new("刷新").build(window, cx))
                .on_click(cx.listener(|_, _, _, cx| {
                    let entity = cx.entity();
                    cx.defer(move |app_cx| {
                        entity.update(app_cx, |view, cx| {
                            view.start_scan(cx);
                        });
                    });
                }));
        }

        let clear_btn = div()
            .id("fl-clear")
            .w(px(24.0))
            .h(px(24.0))
            .flex_shrink_0()
            .rounded_full()
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .text_color(muted.opacity(0.75))
            .hover(move |s| s.bg(danger.opacity(0.12)).text_color(danger))
            .active(move |s| s.bg(danger.opacity(0.20)).text_color(danger))
            .tooltip(|window, cx| Tooltip::new("清空").build(window, cx))
            .on_click(cx.listener(|_, _, _, cx| {
                let entity = cx.entity();
                cx.defer(move |app_cx| {
                    entity.update(app_cx, |view, cx| {
                        view.clear_targets(cx);
                    });
                });
            }))
            .child(Icon::new(IconName::Trash).size(px(13.0)));

        let mut target_info = h_flex()
            .id("fl-target-info")
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_2()
            .tooltip(move |window, cx| Tooltip::new(tooltip_text.clone()).build(window, cx))
            .child(
                Icon::new(IconName::FileLock)
                    .size(px(14.0))
                    .flex_shrink_0()
                    .text_color(accent),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .truncate()
                    .child(summary),
            );
        if self.truncated {
            target_info = target_info.child(
                div()
                    .flex_shrink_0()
                    .px_1p5()
                    .py(px(1.0))
                    .rounded_full()
                    .bg(cx.theme().secondary)
                    .text_size(px(10.0))
                    .text_color(muted)
                    .child(format!("前 {DEFAULT_MAX_FILES} 项")),
            );
        }

        h_flex()
            .w_full()
            .h(px(36.0))
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap_1p5()
            .pl(px(12.0))
            .pr(px(6.0))
            .rounded(px(10.0))
            .bg(card_bg)
            .border_1()
            .border_color(border)
            .child(target_info)
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(2.0))
                    .child(refresh_btn)
                    .child(clear_btn),
            )
    }

    fn render_results(&self, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.scan_state {
            ScanState::Idle => {
                super::render_empty_placeholder(IconName::FileLock, "拖入文件或文件夹", cx)
                    .into_any_element()
            }
            ScanState::Scanning => {
                super::render_empty_placeholder(IconName::RefreshCw, "检测中…", cx)
                    .into_any_element()
            }
            ScanState::Done(processes) if processes.is_empty() => {
                super::render_empty_placeholder(IconName::LockOpen, "未被占用", cx)
                    .into_any_element()
            }
            ScanState::Done(processes) => {
                let cards: Vec<_> = processes
                    .iter()
                    .map(|process| {
                        let pid = process.pid;
                        let err = self.pid_errors.get(&pid);
                        let terminating = self.terminating_pids.contains(&pid);
                        render_process_card(
                            process,
                            err,
                            terminating,
                            Box::new(cx.listener(move |_, _, _, cx| {
                                let entity = cx.entity();
                                cx.defer(move |app_cx| {
                                    entity.update(app_cx, |view, cx| {
                                        view.terminate_pid(pid, cx);
                                    });
                                });
                            })),
                            cx,
                        )
                    })
                    .collect();

                v_flex()
                    .id("file-lock-card-scroll")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .gap_2()
                    .children(cards)
                    .into_any_element()
            }
            ScanState::Error(msg) => {
                let tooltip_msg = msg.clone();
                super::render_empty_placeholder(IconName::OctagonX, "检测失败", cx)
                    .id("fl-scan-error")
                    .tooltip(move |window, cx| Tooltip::new(tooltip_msg.clone()).build(window, cx))
                    .into_any_element()
            }
        }
    }
}

impl Render for FileLockTabView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.targets.is_empty() {
            return v_flex()
                .size_full()
                .min_h_0()
                .child(self.render_drop_zone(cx))
                .into_any_element();
        }

        let is_dark = cx.theme().is_dark();
        let accent = sticky_note_accent(is_dark);

        v_flex()
            .id("file-lock-loaded-root")
            .size_full()
            .min_h_0()
            .gap_2p5()
            .rounded(px(12.0))
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                style.bg(accent.opacity(if is_dark { 0.08 } else { 0.05 }))
            })
            .on_drop::<ExternalPaths>(cx.listener(|_, paths: &ExternalPaths, _, cx| {
                let dropped: Vec<PathBuf> = paths.paths().to_vec();
                let entity = cx.entity();
                cx.defer(move |app_cx| {
                    entity.update(app_cx, |view, cx| {
                        view.set_targets(dropped, cx);
                    });
                });
            }))
            .child(self.render_target_bar(cx))
            .child(self.render_results(cx))
            .into_any_element()
    }
}
