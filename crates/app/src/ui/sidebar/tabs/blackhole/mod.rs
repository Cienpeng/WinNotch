mod card;
mod thumbnails;

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use blackhole::{BlackholeService, StashedFile};
use core_state::{AppCommand, EventBus, EventRecvError, StateEvent};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AsyncApp, Context, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement as _, Pixels, Point, Render, Styled as _, Task, Window, div,
};

use crate::state::AppRuntime;
use card::{CardHandlers, render_file_card};
use thumbnails::{DecodedThumbnail, ThumbnailCache};

/// Pointer displacement required before starting a native `DoDragDrop` drag-out session.
const DRAG_START_THRESHOLD_PX: f32 = 6.0;

/// Duration to show transient `已复制` feedback on card/toolbar copy buttons.
const COPY_FEEDBACK_DURATION: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CopyFeedbackTarget {
    Item(i64),
    All,
}

/// Interactive File Blackhole management view inside `sidebar_win`.
pub(in crate::ui::sidebar) struct BlackholeTabView {
    event_bus: EventBus,
    service: Option<BlackholeService>,
    files: Vec<StashedFile>,
    thumbnails: ThumbnailCache,
    copied_feedback: Option<CopyFeedbackTarget>,
    pending_drag: Option<(PathBuf, Point<Pixels>)>,
    sidebar_visible: bool,
    dirty: bool,
    _event_task: Task<()>,
    _refresh_task: Option<Task<()>>,
    _feedback_task: Option<Task<()>>,
}

impl BlackholeTabView {
    /// Initializes the Blackhole tab view from `AppRuntime` and triggers an initial index refresh.
    pub(in crate::ui::sidebar) fn new(cx: &mut Context<Self>) -> Self {
        let (event_bus, service) = {
            let runtime = cx.global::<AppRuntime>();
            (runtime.event_bus(), runtime.blackhole_service())
        };
        let event_task = Self::spawn_event_listener(&event_bus, cx);
        let mut view = Self {
            event_bus,
            service,
            files: Vec::new(),
            thumbnails: ThumbnailCache::default(),
            copied_feedback: None,
            pending_drag: None,
            sidebar_visible: true,
            dirty: false,
            _event_task: event_task,
            _refresh_task: None,
            _feedback_task: None,
        };
        view.refresh_files(cx);
        view
    }

    pub(super) fn apply_loaded_thumbnails(
        &mut self,
        loaded: Vec<DecodedThumbnail>,
        cx: &mut Context<Self>,
    ) {
        self.thumbnails.apply_loaded(loaded, cx);
        cx.notify();
    }

    fn spawn_event_listener(event_bus: &EventBus, cx: &mut Context<Self>) -> Task<()> {
        let mut rx = event_bus.subscribe();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            loop {
                match rx.recv().await {
                    Ok(StateEvent::BlackholeFilesIngested { .. })
                    | Ok(StateEvent::BlackholeCountChanged(_)) => {
                        if this
                            .update(cx, |view, cx| {
                                if view.sidebar_visible {
                                    view.refresh_files(cx);
                                } else {
                                    view.dirty = true;
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(StateEvent::SidebarVisibilityChanged(true)) => {
                        if this
                            .update(cx, |view, cx| {
                                view.sidebar_visible = true;
                                if view.dirty {
                                    view.dirty = false;
                                    view.refresh_files(cx);
                                } else {
                                    view.thumbnails.ensure_loaded(&view.files, cx);
                                    cx.notify();
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(StateEvent::SidebarVisibilityChanged(false)) => {
                        if this
                            .update(cx, |view, cx| {
                                view.sidebar_visible = false;
                                view.thumbnails.clear(cx);
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(StateEvent::ConfigChanged(cfg)) => {
                        if this
                            .update(cx, |view, cx| {
                                if !cfg.features().blackhole() {
                                    view._refresh_task = None;
                                    view._feedback_task = None;
                                    view.copied_feedback = None;
                                    view.pending_drag = None;
                                    view.thumbnails.clear(cx);
                                    view.dirty = true;
                                } else if view.dirty && view.sidebar_visible {
                                    view.dirty = false;
                                    view.refresh_files(cx);
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(StateEvent::ServicesChanged) => {
                        if this
                            .update(cx, |view, cx| {
                                if view.service.is_none()
                                    && let Some(service) =
                                        cx.global::<AppRuntime>().blackhole_service()
                                {
                                    view.service = Some(service);
                                    if view.sidebar_visible {
                                        view.dirty = false;
                                        view.refresh_files(cx);
                                    } else {
                                        view.dirty = true;
                                    }
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(StateEvent::QuitRequested) | Err(EventRecvError::Closed) => break,
                    Ok(_) | Err(EventRecvError::Lagged(_)) => {}
                }
            }
        })
    }

    fn refresh_files(&mut self, cx: &mut Context<Self>) {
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
                    let active: HashSet<PathBuf> = files.iter().map(|f| f.path.clone()).collect();
                    let count = files.len();
                    view.files = files;
                    view.thumbnails.prune_unused(&active, cx);
                    view.thumbnails.ensure_loaded(&view.files, cx);
                    let _ = view
                        .event_bus
                        .send_command(AppCommand::SyncBlackholeCount(count));
                    cx.notify();
                }
                Err(err) => {
                    tracing::warn!(?err, "[blackhole-ui] failed to refresh stashed file list");
                }
            });
        }));
    }

    fn remove_item(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.remove_file(id) })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(remaining) => {
                    let count_changed = remaining != view.files.len();
                    let _ = view
                        .event_bus
                        .send_command(AppCommand::SyncBlackholeCount(remaining));
                    if !count_changed && view.sidebar_visible {
                        view.refresh_files(cx);
                    }
                }
                Err(err) => tracing::warn!(?err, id, "[blackhole-ui] failed to remove entry"),
            });
        })
        .detach();
    }

    fn prune_missing(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.prune_missing() })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok((removed, remaining)) => {
                    tracing::info!(removed, remaining, "[blackhole-ui] pruned missing entries");
                    if removed > 0 {
                        let count_changed = remaining != view.files.len();
                        let _ = view
                            .event_bus
                            .send_command(AppCommand::SyncBlackholeCount(remaining));
                        if !count_changed && view.sidebar_visible {
                            view.refresh_files(cx);
                        }
                    }
                }
                Err(err) => tracing::warn!(?err, "[blackhole-ui] failed to prune missing entries"),
            });
        })
        .detach();
    }

    fn clear_all(&mut self, cx: &mut Context<Self>) {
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
                    view.thumbnails.clear(cx);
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

    fn copy_paths(
        &mut self,
        paths: Vec<PathBuf>,
        target: CopyFeedbackTarget,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        // Run Win32 clipboard APIs off the UI thread so OpenClipboard retries or
        // clipboard-update messages never block or re-enter GPUI App borrows.
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { win_platform::copy_files_to_clipboard(&paths) })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(copied) => {
                    tracing::info!(copied, "[blackhole-ui] copied CF_HDROP files to clipboard");
                    view.copied_feedback = Some(target);
                    view._feedback_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
                        cx.background_executor().timer(COPY_FEEDBACK_DURATION).await;
                        let _ = this.update(cx, |view, cx| {
                            if view.copied_feedback == Some(target) {
                                view.copied_feedback = None;
                                cx.notify();
                            }
                        });
                    }));
                    cx.notify();
                }
                Err(err) => {
                    tracing::warn!(?err, "[blackhole-ui] failed to copy files to clipboard")
                }
            });
        })
        .detach();
    }

    fn reveal_path(&self, path: &std::path::Path) {
        if let Err(err) = win_platform::reveal_in_explorer(path) {
            tracing::warn!(
                ?err,
                ?path,
                "[blackhole-ui] failed to reveal file in explorer"
            );
        }
    }

    fn handle_mouse_move(&mut self, event: &MouseMoveEvent) {
        let Some((path, start)) = self.pending_drag.clone() else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.pending_drag = None;
            return;
        }
        let dx = event.position.x.as_f32() - start.x.as_f32();
        let dy = event.position.y.as_f32() - start.y.as_f32();
        if dx.hypot(dy) < DRAG_START_THRESHOLD_PX {
            return;
        }
        self.pending_drag = None;
        // Dispatch out through EventBus so blocking DoDragDrop runs outside GPUI borrows.
        if let Err(err) = self
            .event_bus
            .send_command(AppCommand::StartBlackholeDragOut(vec![path]))
        {
            tracing::warn!(
                ?err,
                "[blackhole-ui] failed to dispatch StartBlackholeDragOut"
            );
        }
    }

    fn render_toolbar(
        &self,
        existing_count: usize,
        missing_count: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let total = self.files.len();
        let all_copied = self.copied_feedback == Some(CopyFeedbackTarget::All);
        let summary = if missing_count > 0 {
            format!("共 {total} 项 · {missing_count} 项失效")
        } else {
            format!("共 {total} 项")
        };

        let copy_all_btn = if all_copied {
            super::render_toolbar_icon_button(
                "bh-copy-all",
                IconName::Check,
                28.0,
                13.0,
                false,
                true,
                super::ToolbarButtonTone::Success,
                "已复制",
                None,
                cx,
            )
        } else {
            let can_copy = existing_count > 0;
            super::render_toolbar_icon_button(
                "bh-copy-all",
                IconName::Copy,
                28.0,
                13.0,
                can_copy,
                false,
                super::ToolbarButtonTone::Accent,
                "复制全部",
                can_copy.then(|| {
                    Box::new(cx.listener(|this, _, _, cx| {
                        let paths: Vec<PathBuf> = this
                            .files
                            .iter()
                            .filter(|f| f.exists)
                            .map(|f| f.path.clone())
                            .collect();
                        this.copy_paths(paths, CopyFeedbackTarget::All, cx);
                    }))
                        as Box<dyn Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App)>
                }),
                cx,
            )
        };

        let mut actions = h_flex().items_center().gap_1p5().child(copy_all_btn);
        if missing_count > 0 {
            actions = actions.child(
                Button::new("bh-prune-missing")
                    .ghost()
                    .xsmall()
                    .icon(IconName::TriangleAlert)
                    .label("清理失效")
                    .tooltip("移除失效索引记录")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.prune_missing(cx);
                    })),
            );
        }
        let can_clear = total > 0;
        actions = actions.child(super::render_toolbar_icon_button(
            "bh-clear-all",
            gpui_kit::assets::IconName::Trash,
            28.0,
            13.0,
            can_clear,
            false,
            super::ToolbarButtonTone::Danger,
            "清空黑洞索引",
            can_clear.then(|| {
                Box::new(cx.listener(|this, _, _, cx| {
                    this.clear_all(cx);
                }))
                    as Box<dyn Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App)>
            }),
            cx,
        ));

        h_flex()
            .w_full()
            .flex_shrink_0()
            .justify_between()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .truncate()
                    .child(summary),
            )
            .child(actions)
    }
}

impl Render for BlackholeTabView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let existing_count = self.files.iter().filter(|f| f.exists).count();
        let missing_count = self.files.len().saturating_sub(existing_count);

        let body = if self.files.is_empty() {
            super::render_empty_placeholder(IconName::Inbox, "暂无文件", cx).into_any_element()
        } else {
            let cards: Vec<_> = self
                .files
                .iter()
                .map(|file| {
                    let id = file.id;
                    let thumb = self.thumbnails.get(&file.path);
                    let is_copied = self.copied_feedback == Some(CopyFeedbackTarget::Item(id));
                    render_file_card(
                        file,
                        thumb,
                        is_copied,
                        CardHandlers {
                            on_drag_press: Box::new(cx.listener(
                                move |this, ev: &MouseDownEvent, _, _| {
                                    if let Some(f) = this.files.iter().find(|f| f.id == id) {
                                        this.pending_drag = Some((f.path.clone(), ev.position));
                                    }
                                },
                            )),
                            on_copy: Box::new(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.pending_drag = None;
                                if let Some(path) = this
                                    .files
                                    .iter()
                                    .find(|f| f.id == id)
                                    .map(|f| f.path.clone())
                                {
                                    this.copy_paths(vec![path], CopyFeedbackTarget::Item(id), cx);
                                }
                            })),
                            on_reveal: Box::new(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.pending_drag = None;
                                if let Some(f) = this.files.iter().find(|f| f.id == id) {
                                    this.reveal_path(&f.path);
                                }
                            })),
                            on_remove: Box::new(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.pending_drag = None;
                                this.remove_item(id, cx);
                            })),
                        },
                        cx,
                    )
                })
                .collect();

            super::solid_list_panel(cx)
                .child(
                    v_flex()
                        .id("blackhole-card-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .gap_2()
                        .pr_1()
                        .children(cards),
                )
                .into_any_element()
        };

        v_flex()
            .size_full()
            .min_h_0()
            .gap_3()
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, _| {
                this.handle_mouse_move(ev);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.pending_drag = None;
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.pending_drag = None;
                }),
            )
            .child(self.render_toolbar(existing_count, missing_count, cx))
            .child(body)
    }
}
