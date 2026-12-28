mod actions;
mod card;
mod ext_badge;

use std::path::PathBuf;

use blackhole::{BlackholeService, StashedFile};
use core_state::{AppCommand, EventBus, EventRecvError, StateEvent};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, AsyncApp, Context, Entity, InteractiveElement as _, IntoElement,
    KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement as _, Pixels, Point,
    Render, Styled as _, Subscription, Task, Window, actions as gpui_actions, div,
};

use crate::state::AppRuntime;
use card::{CardHandlers, render_file_card};

/// Pointer displacement required before starting a native `DoDragDrop` drag-out session.
const DRAG_START_THRESHOLD_PX: f32 = 6.0;

pub(super) const BLACKHOLE_TAG_EDIT_KEY_CONTEXT: &str = "BlackholeTagEdit";

gpui_actions!(blackhole_tag, [CancelTagEdit]);

/// Registers keyboard shortcuts scoped to File Blackhole inline tag editing (`Esc` cancels edit).
pub(in crate::ui::sidebar) fn init_keybindings(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "escape",
        CancelTagEdit,
        Some(BLACKHOLE_TAG_EDIT_KEY_CONTEXT),
    )]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CopyFeedbackTarget {
    Item(i64),
    All,
}

/// Interactive File Blackhole management view inside `sidebar_win`.
pub(in crate::ui::sidebar) struct BlackholeTabView {
    pub(super) event_bus: EventBus,
    pub(super) service: Option<BlackholeService>,
    pub(super) files: Vec<StashedFile>,
    pub(super) copied_feedback: Option<CopyFeedbackTarget>,
    pub(super) pending_drag: Option<(PathBuf, Point<Pixels>)>,
    pub(super) editing_tag_id: Option<i64>,
    pub(super) tag_input: Entity<InputState>,
    pub(super) sidebar_visible: bool,
    pub(super) dirty: bool,
    _subscriptions: Vec<Subscription>,
    _event_task: Task<()>,
    pub(super) _refresh_task: Option<Task<()>>,
    pub(super) _feedback_task: Option<Task<()>>,
}

impl BlackholeTabView {
    /// Initializes the Blackhole tab view from `AppRuntime` and triggers an initial index refresh.
    pub(in crate::ui::sidebar) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (event_bus, service) = {
            let runtime = cx.global::<AppRuntime>();
            (runtime.event_bus(), runtime.blackhole_service())
        };
        let tag_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("输入标签，留空恢复文件名…"));
        let tag_sub = cx.subscribe_in(&tag_input, window, |_, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                cx.defer_in(window, |view, _, cx| {
                    view.save_tag_edit(cx);
                });
            }
        });
        let event_task = Self::spawn_event_listener(&event_bus, cx);
        let mut view = Self {
            event_bus,
            service,
            files: Vec::new(),
            copied_feedback: None,
            pending_drag: None,
            editing_tag_id: None,
            tag_input,
            sidebar_visible: true,
            dirty: false,
            _subscriptions: vec![tag_sub],
            _event_task: event_task,
            _refresh_task: None,
            _feedback_task: None,
        };
        view.refresh_files(cx);
        view
    }

    pub(in crate::ui::sidebar) fn on_sidebar_hidden(&mut self, _cx: &mut Context<Self>) {
        self.sidebar_visible = false;
        self._refresh_task = None;
        self.editing_tag_id = None;
        self.pending_drag = None;
        self.files.clear();
        self.files.shrink_to_fit();
        self.dirty = true;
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
                                let enabled = cx
                                    .global::<AppRuntime>()
                                    .state()
                                    .config()
                                    .features()
                                    .blackhole();
                                if view.sidebar_visible && enabled {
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
                                if !cx
                                    .global::<AppRuntime>()
                                    .state()
                                    .config()
                                    .features()
                                    .blackhole()
                                {
                                    return;
                                }
                                if view.dirty {
                                    view.dirty = false;
                                    view.refresh_files(cx);
                                } else {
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
                                view.on_sidebar_hidden(cx);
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
                                    view.editing_tag_id = None;
                                    view.files.clear();
                                    view.files.shrink_to_fit();
                                    view.dirty = true;
                                    cx.notify();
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
                                let next = cx.global::<AppRuntime>().blackhole_service();
                                let added = view.service.is_none() && next.is_some();
                                let removed = view.service.is_some() && next.is_none();
                                view.service = next;
                                if removed {
                                    view._refresh_task = None;
                                    view.files.clear();
                                    view.dirty = true;
                                    cx.notify();
                                } else if added {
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
                    Err(EventRecvError::Lagged(skipped)) => {
                        tracing::warn!(skipped, "[blackhole-ui] EventBus lagged; resyncing");
                        if this
                            .update(cx, |view, cx| {
                                let runtime = cx.global::<AppRuntime>();
                                view.service = runtime.blackhole_service();
                                view.sidebar_visible = runtime.state().is_sidebar_open();
                                if view.sidebar_visible
                                    && runtime.state().config().features().blackhole()
                                {
                                    view.dirty = false;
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
                    Ok(StateEvent::QuitRequested) | Err(EventRecvError::Closed) => break,
                    Ok(_) => {}
                }
            }
        })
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
                    let is_copied = self.copied_feedback == Some(CopyFeedbackTarget::Item(id));
                    let editing_input =
                        (self.editing_tag_id == Some(id)).then_some(&self.tag_input);
                    render_file_card(
                        file,
                        is_copied,
                        editing_input,
                        CardHandlers {
                            on_drag_press: Box::new(cx.listener(
                                move |this, ev: &MouseDownEvent, _, _| {
                                    if let Some(f) = this.files.iter().find(|f| f.id == id) {
                                        this.pending_drag = Some((f.path.clone(), ev.position));
                                    }
                                },
                            )),
                            on_edit_tag: Box::new(cx.listener(move |_, _, window, cx| {
                                cx.stop_propagation();
                                cx.defer_in(window, move |this, window, cx| {
                                    this.begin_tag_edit(id, window, cx);
                                });
                            })),
                            on_confirm_tag: Box::new(cx.listener(|_, _, window, cx| {
                                cx.stop_propagation();
                                cx.defer_in(window, |this, _, cx| {
                                    this.save_tag_edit(cx);
                                });
                            })),
                            on_cancel_tag: Box::new(cx.listener(|_, _, window, cx| {
                                cx.stop_propagation();
                                cx.defer_in(window, |this, _, cx| {
                                    this.cancel_tag_edit(cx);
                                });
                            })),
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
            .on_action(cx.listener(|this, _: &CancelTagEdit, _, cx| {
                this.cancel_tag_edit(cx);
            }))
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
