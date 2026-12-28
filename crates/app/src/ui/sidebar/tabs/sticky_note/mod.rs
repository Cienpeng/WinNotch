mod card;

use core_state::{AppCommand, EventBus, EventRecvError, StateEvent};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::{
    AppContext as _, AsyncApp, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    Window, div, px, transparent_black,
};
use sticky_note::{StickyNote, StickyNoteService};

use crate::state::AppRuntime;
use crate::theme::sticky_note_accent;
use card::{StickyNoteCardHandlers, render_sticky_note_card};

/// Interactive Sticky Note (`贴一贴`) tab inside `sidebar_win`.
pub(in crate::ui::sidebar) struct StickyNoteTabView {
    event_bus: EventBus,
    service: Option<StickyNoteService>,
    input: Entity<InputState>,
    draft_empty: bool,
    items: Vec<StickyNote>,
    sidebar_visible: bool,
    dirty: bool,
    _subscriptions: Vec<Subscription>,
    _event_task: Task<()>,
    _refresh_task: Option<Task<()>>,
}

impl StickyNoteTabView {
    /// Initializes `StickyNoteTabView` from `AppRuntime`, binds input submit/change, and loads notes.
    pub(in crate::ui::sidebar) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (event_bus, service) = {
            let runtime = cx.global::<AppRuntime>();
            (runtime.event_bus(), runtime.sticky_note_service())
        };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("输入待办…"));
        let input_sub = cx.subscribe_in(
            &input,
            window,
            |view, state, event, window, cx| match event {
                InputEvent::Change => {
                    let is_empty = state.read(cx).value().trim().is_empty();
                    if view.draft_empty != is_empty {
                        view.draft_empty = is_empty;
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => {
                    let text = state.read(cx).value().to_string();
                    let input = state.clone();
                    cx.defer_in(window, move |view, window, cx| {
                        view.submit_text(text, Some((input, window)), cx);
                    });
                }
                _ => {}
            },
        );
        let event_task = Self::spawn_event_listener(&event_bus, cx);

        let mut view = Self {
            event_bus,
            service,
            input,
            draft_empty: true,
            items: Vec::new(),
            sidebar_visible: true,
            dirty: false,
            _subscriptions: vec![input_sub],
            _event_task: event_task,
            _refresh_task: None,
        };
        view.refresh_items(cx);
        view
    }

    pub(in crate::ui::sidebar) fn on_sidebar_hidden(&mut self, _cx: &mut Context<Self>) {
        self.sidebar_visible = false;
        self._refresh_task = None;
        self.items.clear();
        self.items.shrink_to_fit();
        self.dirty = true;
    }

    fn spawn_event_listener(event_bus: &EventBus, cx: &mut Context<Self>) -> Task<()> {
        let mut rx = event_bus.subscribe();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            loop {
                match rx.recv().await {
                    Ok(StateEvent::StickyNotesChanged) => {
                        if this
                            .update(cx, |view, cx| {
                                let enabled = cx
                                    .global::<AppRuntime>()
                                    .state()
                                    .config()
                                    .features()
                                    .sticky_note();
                                if view.sidebar_visible && enabled {
                                    view.refresh_items(cx);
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
                                    .sticky_note()
                                {
                                    return;
                                }
                                if view.dirty {
                                    view.dirty = false;
                                    view.refresh_items(cx);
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
                    Ok(StateEvent::ServicesChanged) => {
                        if this
                            .update(cx, |view, cx| {
                                let next = cx.global::<AppRuntime>().sticky_note_service();
                                let added = view.service.is_none() && next.is_some();
                                let removed = view.service.is_some() && next.is_none();
                                view.service = next;
                                if removed {
                                    view._refresh_task = None;
                                    view.items.clear();
                                    view.items.shrink_to_fit();
                                    view.dirty = true;
                                    cx.notify();
                                } else if added {
                                    if view.sidebar_visible {
                                        view.dirty = false;
                                        view.refresh_items(cx);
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
                        tracing::warn!(skipped, "[sticky-note-ui] EventBus lagged; resyncing");
                        if this
                            .update(cx, |view, cx| {
                                let runtime = cx.global::<AppRuntime>();
                                view.service = runtime.sticky_note_service();
                                view.sidebar_visible = runtime.state().is_sidebar_open();
                                if view.sidebar_visible
                                    && runtime.state().config().features().sticky_note()
                                {
                                    view.dirty = false;
                                    view.refresh_items(cx);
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

    fn refresh_items(&mut self, cx: &mut Context<Self>) {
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
                    view.items = items;
                    cx.notify();
                }
                Err(err) => {
                    tracing::warn!(?err, "[sticky-note-ui] failed to load sticky notes");
                }
            });
        }));
    }

    fn notify_changed(&self) {
        if let Err(err) = self
            .event_bus
            .send_command(AppCommand::NotifyStickyNotesChanged)
        {
            tracing::warn!(?err, "[sticky-note-ui] failed to notify sticky note change");
        }
    }

    fn submit_text(
        &mut self,
        text: String,
        clear_input: Option<(Entity<InputState>, &mut Window)>,
        cx: &mut Context<Self>,
    ) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        let Some(service) = self.service.clone() else {
            return;
        };
        if let Some((input, window)) = clear_input {
            input.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
            self.draft_empty = true;
            cx.notify();
        }
        let payload = trimmed.to_owned();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { service.add(&payload) })
                .await;
            let _ = this.update(cx, |view, _| match result {
                Ok(Some(_)) => {
                    view.notify_changed();
                }
                Ok(None) => {}
                Err(err) => {
                    tracing::warn!(?err, "[sticky-note-ui] failed to add sticky note");
                }
            });
        })
        .detach();
    }

    fn toggle_pin(&mut self, id: String, currently_pinned: bool, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    if currently_pinned {
                        service.unpin(&id)
                    } else {
                        service.pin(&id)
                    }
                })
                .await;
            let _ = this.update(cx, |view, _| match result {
                Ok(true) => {
                    view.notify_changed();
                }
                Ok(false) => {}
                Err(err) => {
                    tracing::warn!(?err, "[sticky-note-ui] failed to toggle sticky note pin");
                }
            });
        })
        .detach();
    }

    fn delete_note(&mut self, id: String, cx: &mut Context<Self>) {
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
                    view.notify_changed();
                }
                Ok(false) => {}
                Err(err) => {
                    tracing::warn!(?err, "[sticky-note-ui] failed to delete sticky note");
                }
            });
        })
        .detach();
    }
}

impl Render for StickyNoteTabView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_dark = cx.theme().is_dark();
        let accent = sticky_note_accent(is_dark);
        let surface_bg = if is_dark {
            cx.theme().secondary
        } else {
            cx.theme().background
        };
        let border_color = cx.theme().border.opacity(0.75);
        let fg = cx.theme().foreground.opacity(0.88);
        let muted = cx.theme().muted_foreground;
        let can_add = !self.draft_empty;

        let input_entity = self.input.clone();
        let mut add_btn = div()
            .id("sn-add")
            .w(px(26.0))
            .h(px(26.0))
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(if can_add {
                accent.opacity(if is_dark { 0.22 } else { 0.14 })
            } else {
                cx.theme()
                    .secondary
                    .opacity(if is_dark { 0.35 } else { 0.55 })
            })
            .text_color(if can_add { accent } else { muted.opacity(0.45) })
            .child(Icon::new(IconName::Plus).size(px(14.0)));

        if can_add {
            add_btn = add_btn
                .cursor_pointer()
                .hover(move |s| s.bg(accent.opacity(if is_dark { 0.32 } else { 0.22 })))
                .active(move |s| s.bg(accent.opacity(if is_dark { 0.40 } else { 0.28 })))
                .tooltip(|window, cx| Tooltip::new("添加").build(window, cx))
                .on_click(cx.listener(move |_, _, window, cx| {
                    let text = input_entity.read(cx).value().to_string();
                    let input = input_entity.clone();
                    cx.defer_in(window, move |view, window, cx| {
                        view.submit_text(text, Some((input, window)), cx);
                    });
                }));
        }

        let input_row = h_flex()
            .w_full()
            .h(px(36.0))
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .pl(px(14.0))
            .pr(px(5.0))
            .rounded_full()
            .bg(surface_bg)
            .border_1()
            .border_color(border_color)
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.input)
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .bg(transparent_black())
                        .border_0()
                        .shadow_none()
                        .rounded_none()
                        .px_0()
                        .py_0()
                        .h_auto()
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(fg),
                ),
            )
            .child(add_btn);

        let body = if self.items.is_empty() {
            super::render_empty_placeholder(IconName::StickyNote, "暂无待办", cx).into_any_element()
        } else {
            let cards: Vec<_> = self
                .items
                .iter()
                .map(|note| {
                    let pin_id = note.id().to_owned();
                    let del_id = note.id().to_owned();
                    let pinned = note.pinned();
                    render_sticky_note_card(
                        note,
                        StickyNoteCardHandlers {
                            on_toggle_pin: Box::new(cx.listener(move |_, _, _, cx| {
                                let id = pin_id.clone();
                                let entity = cx.entity();
                                cx.defer(move |app_cx| {
                                    entity.update(app_cx, |view, cx| {
                                        view.toggle_pin(id, pinned, cx);
                                    });
                                });
                            })),
                            on_delete: Box::new(cx.listener(move |_, _, _, cx| {
                                let id = del_id.clone();
                                let entity = cx.entity();
                                cx.defer(move |app_cx| {
                                    entity.update(app_cx, |view, cx| {
                                        view.delete_note(id, cx);
                                    });
                                });
                            })),
                        },
                        cx,
                    )
                })
                .collect();

            super::solid_list_panel(cx)
                .child(
                    v_flex()
                        .id("sticky-note-card-scroll")
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .gap_2()
                        .children(cards),
                )
                .into_any_element()
        };

        v_flex()
            .size_full()
            .min_h_0()
            .gap_2p5()
            .child(input_row)
            .child(body)
    }
}
