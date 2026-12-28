mod actions;
mod card;
mod thumbnails;
mod top_bar;

use std::collections::HashSet;

use core_state::{EventBus, EventRecvError, StateEvent};
use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::{
    App, AsyncApp, Context, ExternalPaths, FocusHandle, InteractiveElement as _, IntoElement,
    KeyBinding, MouseButton, ParentElement as _, Render, SharedString, Styled as _, Task, Window,
    actions, div, px,
};
use sticker_board::{StickerBoardService, StickerItem};

use crate::state::AppRuntime;
use crate::theme::sticky_note_accent;
use card::{StickerCardHandlers, render_sticker_card};
use thumbnails::{LoadedStickerThumb, StickerThumbCache};

const STICKER_BOARD_KEY_CONTEXT: &str = "StickerBoard";

actions!(sticker_board, [PasteSticker]);

/// Registers keyboard shortcuts scoped to the `贴图板` sidebar tab (`Ctrl+V` to paste image).
pub(crate) fn init_keybindings(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "ctrl-v",
        PasteSticker,
        Some(STICKER_BOARD_KEY_CONTEXT),
    )]);
}

/// Interactive Sticker Board (`贴图板`) tab inside `sidebar_win`.
pub(in crate::ui::sidebar) struct StickerBoardTabView {
    event_bus: EventBus,
    service: Option<StickerBoardService>,
    items: Vec<StickerItem>,
    open_ids: HashSet<String>,
    thumbnails: StickerThumbCache,
    status_hint: Option<SharedString>,
    focus_handle: FocusHandle,
    sidebar_visible: bool,
    dirty: bool,
    _event_task: Task<()>,
    _refresh_task: Option<Task<()>>,
    _hint_task: Option<Task<()>>,
}

impl StickerBoardTabView {
    /// Initializes `StickerBoardTabView` from `AppRuntime` and loads indexed local sticker paths.
    pub(in crate::ui::sidebar) fn new(cx: &mut Context<Self>) -> Self {
        let (event_bus, service) = {
            let runtime = cx.global::<AppRuntime>();
            (runtime.event_bus(), runtime.sticker_board_service())
        };
        let event_task = Self::spawn_event_listener(&event_bus, cx);
        let mut view = Self {
            event_bus,
            service,
            items: Vec::new(),
            open_ids: HashSet::new(),
            thumbnails: StickerThumbCache::default(),
            status_hint: None,
            focus_handle: cx.focus_handle(),
            sidebar_visible: true,
            dirty: false,
            _event_task: event_task,
            _refresh_task: None,
            _hint_task: None,
        };
        view.refresh_items(cx);
        view
    }

    /// Returns a cloned focus handle so `SidebarView` can focus this tab for `Ctrl+V`.
    pub(in crate::ui::sidebar) fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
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
        self.open_ids.clear();
        self.thumbnails.clear(Some(window), cx);
        self.dirty = true;
    }

    pub(super) fn apply_loaded_thumbnails(
        &mut self,
        wave: u64,
        loaded: Vec<LoadedStickerThumb>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.thumbnails.apply_loaded(wave, loaded, cx)
    }

    fn spawn_event_listener(event_bus: &EventBus, cx: &mut Context<Self>) -> Task<()> {
        let mut rx = event_bus.subscribe();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            loop {
                match rx.recv().await {
                    Ok(StateEvent::StickerWindowsChanged) => {
                        if this
                            .update(cx, |view, cx| {
                                if view.sidebar_visible {
                                    view.sync_open_ids(cx);
                                    cx.notify();
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(StateEvent::StickerBoardChanged) => {
                        if this
                            .update(cx, |view, cx| {
                                let enabled = cx
                                    .global::<AppRuntime>()
                                    .state()
                                    .config()
                                    .features()
                                    .sticker_board();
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
                                    .sticker_board()
                                {
                                    return;
                                }
                                if view.dirty {
                                    view.dirty = false;
                                    view.refresh_items(cx);
                                } else {
                                    view.sync_open_ids(cx);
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
                                view.open_ids.clear();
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
                                if !cfg.features().sticker_board() {
                                    view._refresh_task = None;
                                    view._hint_task = None;
                                    view.status_hint = None;
                                    view.items.clear();
                                    view.items.shrink_to_fit();
                                    view.open_ids.clear();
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
                                let next = cx.global::<AppRuntime>().sticker_board_service();
                                let added = view.service.is_none() && next.is_some();
                                let removed = view.service.is_some() && next.is_none();
                                view.service = next;
                                if removed {
                                    view._refresh_task = None;
                                    view.items.clear();
                                    view.items.shrink_to_fit();
                                    view.open_ids.clear();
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
                        tracing::warn!(skipped, "[sticker-board-ui] EventBus lagged; resyncing");
                        if this
                            .update(cx, |view, cx| {
                                let runtime = cx.global::<AppRuntime>();
                                view.service = runtime.sticker_board_service();
                                view.sidebar_visible = runtime.state().is_sidebar_open();
                                if view.sidebar_visible
                                    && runtime.state().config().features().sticker_board()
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

    fn render_top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let paste_entity = cx.entity();
        let clear_entity = cx.entity();
        top_bar::render_top_bar(
            self.items.is_empty(),
            self.status_hint.as_ref(),
            move |app_cx| {
                let entity = paste_entity.clone();
                app_cx.defer(move |cx| {
                    entity.update(cx, |view, cx| {
                        view.paste_from_clipboard(cx);
                    });
                });
            },
            move |app_cx| {
                let entity = clear_entity.clone();
                app_cx.defer(move |cx| {
                    entity.update(cx, |view, cx| {
                        view.clear_all(cx);
                    });
                });
            },
            cx,
        )
    }

    fn render_grid(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.items.is_empty() {
            return super::render_dashed_drop_placeholder(
                IconName::Images,
                "拖入图片或粘贴截图",
                cx,
            )
            .into_any_element();
        }

        let mut rows = Vec::new();
        for pair in self.items.chunks(2) {
            let mut row = h_flex().w_full().gap_2();
            for item in pair {
                let toggle_id = item.id.clone();
                let del_id = item.id.clone();
                let thumb = self.thumbnails.get(&item.id);
                let is_floating = self.open_ids.contains(&item.id);
                row = row.child(render_sticker_card(
                    item,
                    thumb,
                    is_floating,
                    StickerCardHandlers {
                        on_toggle: Box::new(cx.listener(move |_, _, _, cx| {
                            let id = toggle_id.clone();
                            let entity = cx.entity();
                            cx.defer(move |app_cx| {
                                entity.update(app_cx, |view, cx| {
                                    view.toggle_sticker(id, cx);
                                });
                            });
                        })),
                        on_delete: Box::new(cx.listener(move |_, _, _, cx| {
                            let id = del_id.clone();
                            let entity = cx.entity();
                            cx.defer(move |app_cx| {
                                entity.update(app_cx, |view, cx| {
                                    view.delete_sticker(id, cx);
                                });
                            });
                        })),
                    },
                    cx,
                ));
            }
            if pair.len() == 1 {
                row = row.child(div().flex_1().min_w_0());
            }
            rows.push(row);
        }

        v_flex()
            .id("sticker-board-grid-scroll")
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .gap_2()
            .children(rows)
            .into_any_element()
    }
}

impl Render for StickerBoardTabView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_dark = cx.theme().is_dark();
        let accent = sticky_note_accent(is_dark);

        v_flex()
            .id("sticker-board-root")
            .size_full()
            .min_h_0()
            .gap_2p5()
            .rounded(px(12.0))
            .key_context(STICKER_BOARD_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus_handle, cx);
                }),
            )
            .on_action(cx.listener(|_, _: &PasteSticker, _, cx| {
                let entity = cx.entity();
                cx.defer(move |app_cx| {
                    entity.update(app_cx, |view, cx| {
                        view.paste_from_clipboard(cx);
                    });
                });
            }))
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                style.bg(accent.opacity(if is_dark { 0.08 } else { 0.05 }))
            })
            .on_drop::<ExternalPaths>(cx.listener(|_, paths: &ExternalPaths, _, cx| {
                let dropped = paths.paths().to_vec();
                let entity = cx.entity();
                cx.defer(move |app_cx| {
                    entity.update(app_cx, |view, cx| {
                        view.import_paths(dropped, cx);
                    });
                });
            }))
            .child(self.render_top_bar(cx))
            .child(self.render_grid(cx))
    }
}
