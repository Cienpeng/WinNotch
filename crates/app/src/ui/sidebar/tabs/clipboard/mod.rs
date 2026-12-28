mod actions;
mod card;
mod card_body;
mod filter_bar;
mod thumbnails;

use clipboard::{ClipboardItem, ClipboardQuery, ClipboardService};
use core_state::{EventBus, EventRecvError, StateEvent};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{IconName, v_flex};
use gpui_kit::{
    AppContext as _, AsyncApp, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Subscription, Task, Window,
};

use crate::state::AppRuntime;
use card::{CardHandlers, render_clipboard_card};
use filter_bar::{ClipboardFilter, render_filter_bar};
use thumbnails::{DecodedPngThumbnail, ThumbnailCache};

const SEARCH_RESULT_LIMIT: usize = 150;

/// Interactive Semantic Clipboard History tab inside `sidebar_win`.
pub(in crate::ui::sidebar) struct ClipboardTabView {
    event_bus: EventBus,
    service: Option<ClipboardService>,
    search_input: Entity<InputState>,
    keyword: String,
    active_filter: ClipboardFilter,
    items: Vec<ClipboardItem>,
    thumbnails: ThumbnailCache,
    copied_item_id: Option<i64>,
    sidebar_visible: bool,
    dirty: bool,
    _subscriptions: Vec<Subscription>,
    _event_task: Task<()>,
    _refresh_task: Option<Task<()>>,
    _writeback_task: Option<Task<()>>,
}

impl ClipboardTabView {
    /// Initializes `ClipboardTabView` from `AppRuntime`, binds search input, and loads history.
    pub(in crate::ui::sidebar) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (event_bus, service) = {
            let runtime = cx.global::<AppRuntime>();
            (runtime.event_bus(), runtime.clipboard_service())
        };
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("搜索剪贴板"));
        let input_sub = cx.subscribe_in(&search_input, window, |view, state, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                let next_kw = state.read(cx).value().to_string();
                if view.keyword != next_kw {
                    view.keyword = next_kw;
                    view.refresh_items_debounced(cx);
                }
            }
        });
        let event_task = Self::spawn_event_listener(&event_bus, cx);

        let mut view = Self {
            event_bus,
            service,
            search_input,
            keyword: String::new(),
            active_filter: ClipboardFilter::All,
            items: Vec::new(),
            thumbnails: ThumbnailCache::default(),
            copied_item_id: None,
            sidebar_visible: true,
            dirty: false,
            _subscriptions: vec![input_sub],
            _event_task: event_task,
            _refresh_task: None,
            _writeback_task: None,
        };
        view.refresh_items(cx);
        view
    }

    pub(in crate::ui::sidebar) fn on_sidebar_hidden(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sidebar_visible = false;
        self._refresh_task = None;
        self.items.clear();
        self.items.shrink_to_fit();
        self.thumbnails.clear(Some(window), cx);
        self.dirty = true;
    }

    pub(super) fn apply_loaded_thumbnails(
        &mut self,
        wave: u64,
        loaded: Vec<DecodedPngThumbnail>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.thumbnails.apply_loaded(wave, loaded, cx) {
            cx.notify();
            true
        } else {
            false
        }
    }

    fn spawn_event_listener(event_bus: &EventBus, cx: &mut Context<Self>) -> Task<()> {
        let mut rx = event_bus.subscribe();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            loop {
                match rx.recv().await {
                    Ok(StateEvent::ClipboardHistoryChanged) => {
                        if this
                            .update(cx, |view, cx| {
                                let enabled = cx
                                    .global::<AppRuntime>()
                                    .state()
                                    .config()
                                    .features()
                                    .clipboard();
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
                                    .clipboard()
                                {
                                    return;
                                }
                                if view.dirty {
                                    view.dirty = false;
                                    view.refresh_items(cx);
                                } else {
                                    view.thumbnails.ensure_loaded(&view.items, cx);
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
                                view._refresh_task = None;
                                view.items.clear();
                                view.items.shrink_to_fit();
                                view.thumbnails.clear(None, cx);
                                view.dirty = true;
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(StateEvent::ConfigChanged(cfg)) => {
                        if this
                            .update(cx, |view, cx| {
                                if !cfg.features().clipboard() {
                                    view._refresh_task = None;
                                    view._writeback_task = None;
                                    view.copied_item_id = None;
                                    view.items.clear();
                                    view.items.shrink_to_fit();
                                    view.thumbnails.clear(None, cx);
                                    view.dirty = true;
                                    cx.notify();
                                } else if view.dirty && view.sidebar_visible {
                                    view.dirty = false;
                                    view.refresh_items(cx);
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
                                let next = cx.global::<AppRuntime>().clipboard_service();
                                let added = view.service.is_none() && next.is_some();
                                let removed = view.service.is_some() && next.is_none();
                                view.service = next;
                                if removed {
                                    view._refresh_task = None;
                                    view.items.clear();
                                    view.items.shrink_to_fit();
                                    view.thumbnails.clear(None, cx);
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
                        tracing::warn!(skipped, "[clipboard-ui] EventBus lagged; resyncing");
                        if this
                            .update(cx, |view, cx| {
                                let runtime = cx.global::<AppRuntime>();
                                view.service = runtime.clipboard_service();
                                view.sidebar_visible = runtime.state().is_sidebar_open();
                                if view.sidebar_visible
                                    && runtime.state().config().features().clipboard()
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

    pub(super) fn current_query(&self) -> ClipboardQuery {
        let (kind_filter, pinned_only) = self.active_filter.as_query_parts();
        ClipboardQuery::new()
            .with_keyword(self.keyword.clone())
            .with_kind(kind_filter)
            .with_pinned_only(pinned_only)
            .with_limit(SEARCH_RESULT_LIMIT)
    }
}

impl Render for ClipboardTabView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_keyword = !self.keyword.trim().is_empty();
        let unpinned_count = self.items.iter().filter(|item| !item.pinned).count();
        let toolbar = render_filter_bar(
            &self.search_input,
            self.active_filter,
            has_keyword,
            self.items.len(),
            unpinned_count,
            Box::new(cx.listener(|this, filter: &ClipboardFilter, _, cx| {
                if this.active_filter != *filter {
                    this.active_filter = *filter;
                    this.refresh_items(cx);
                }
            })),
            Box::new(cx.listener(|this, _, _, cx| {
                this.clear_unpinned(cx);
            })),
            cx,
        );

        let body = if self.items.is_empty() {
            let empty_title = if has_keyword || self.active_filter != ClipboardFilter::All {
                "无匹配记录"
            } else {
                "暂无记录"
            };
            super::render_empty_placeholder(IconName::Copy, empty_title, cx).into_any_element()
        } else {
            let cards: Vec<_> = self
                .items
                .iter()
                .map(|item| {
                    let id = item.id;
                    let thumb = item
                        .image_path
                        .as_deref()
                        .and_then(|path| self.thumbnails.get(path));
                    let is_copied = self.copied_item_id == Some(id);
                    render_clipboard_card(
                        item,
                        thumb,
                        is_copied,
                        CardHandlers {
                            on_select: Box::new(cx.listener(move |this, _, _, cx| {
                                this.select_item_by_id(id, cx);
                            })),
                            on_view_detail: Box::new(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.open_detail_by_id(id, cx);
                            })),
                            on_toggle_pin: Box::new(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle_pin(id, cx);
                            })),
                            on_delete: Box::new(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.delete_item(id, cx);
                            })),
                        },
                        cx,
                    )
                })
                .collect();

            super::solid_list_panel(cx)
                .child(
                    v_flex()
                        .id("clipboard-card-scroll")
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
            .child(toolbar)
            .child(body)
    }
}
