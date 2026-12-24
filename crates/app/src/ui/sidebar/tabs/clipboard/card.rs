use std::sync::Arc;

use clipboard::ClipboardItem;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, ClickEvent, Image, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::card_body::{kind_icon, render_semantic_body};
use crate::theme::sticky_note_accent;

pub(super) type CardClickFn = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Event callbacks wired into each semantic clipboard card.
pub(super) struct CardHandlers {
    pub(super) on_select: CardClickFn,
    pub(super) on_toggle_pin: CardClickFn,
    pub(super) on_delete: CardClickFn,
}

/// Renders a semantic clipboard card with preview body and pin/delete footer actions.
pub(super) fn render_clipboard_card(
    item: &ClipboardItem,
    thumbnail: Option<Arc<Image>>,
    is_copied: bool,
    handlers: CardHandlers,
    cx: &App,
) -> impl IntoElement + use<> {
    let card_id = ("cb-card", item.id.max(0) as usize);
    let pin_id = ("cb-pin", item.id.max(0) as usize);
    let del_id = ("cb-del", item.id.max(0) as usize);

    let is_dark = cx.theme().is_dark();
    let accent = sticky_note_accent(is_dark);
    let bg = if is_dark {
        cx.theme().secondary
    } else {
        cx.theme().background
    };
    let hover_bg = if is_dark {
        cx.theme().secondary_hover
    } else {
        cx.theme().muted
    };
    let border = if item.pinned {
        accent.opacity(if is_dark { 0.34 } else { 0.28 })
    } else {
        cx.theme().border.opacity(0.65)
    };
    let muted = cx.theme().muted_foreground;
    let radius = cx.theme().radius;
    let success_color = cx.theme().success;
    let pinned = item.pinned;

    let body = render_semantic_body(item, thumbnail, cx);
    let meta_label = if is_copied {
        "已写入剪贴板".to_owned()
    } else if let Some(app) = item.source_app.as_deref() {
        format!("{} · {}", item.formatted_updated_time(), app)
    } else {
        item.formatted_updated_time()
    };

    let pin_btn = div()
        .id(pin_id)
        .w(px(24.0))
        .h(px(24.0))
        .flex_shrink_0()
        .rounded_full()
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_color(if pinned { accent } else { muted.opacity(0.55) })
        .bg(if pinned {
            accent.opacity(if is_dark { 0.16 } else { 0.10 })
        } else {
            accent.opacity(0.0)
        })
        .hover(move |s| {
            s.bg(accent.opacity(if pinned {
                if is_dark { 0.26 } else { 0.18 }
            } else if is_dark {
                0.18
            } else {
                0.12
            }))
            .text_color(accent)
        })
        .active(move |s| s.bg(accent.opacity(if is_dark { 0.34 } else { 0.24 })))
        .tooltip(move |window, cx| {
            Tooltip::new(if pinned {
                "取消置顶"
            } else {
                "置顶（不会被自动清理）"
            })
            .build(window, cx)
        })
        .on_click(handlers.on_toggle_pin)
        .child(Icon::new(gpui_kit::assets::IconName::Pin).size(px(13.0)));

    let actions = h_flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(pin_btn)
        .child(
            Button::new(del_id)
                .ghost()
                .xsmall()
                .icon(IconName::Close)
                .tooltip("删除此记录")
                .on_click(handlers.on_delete),
        );

    let footer = h_flex()
        .w_full()
        .justify_between()
        .items_center()
        .gap_2()
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_1p5()
                .child(
                    Icon::new(if is_copied {
                        IconName::Check
                    } else {
                        kind_icon(item.kind)
                    })
                    .size(px(11.0))
                    .text_color(if is_copied {
                        success_color
                    } else if pinned {
                        accent
                    } else {
                        muted
                    }),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(11.0))
                        .text_color(if is_copied { success_color } else { muted })
                        .child(meta_label),
                ),
        )
        .child(actions);

    v_flex()
        .id(card_id)
        .w_full()
        .gap_1p5()
        .px_2p5()
        .py_2()
        .rounded(radius)
        .border_1()
        .border_color(border)
        .bg(bg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_click(handlers.on_select)
        .child(body)
        .child(footer)
}
