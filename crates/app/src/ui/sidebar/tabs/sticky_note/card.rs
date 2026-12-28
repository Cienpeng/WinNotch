use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex};
use gpui_kit::{
    App, ClickEvent, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    px,
};
use sticky_note::StickyNote;

use crate::theme::sticky_note_accent;

pub(super) type NoteActionFn = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Callbacks attached to a sticky-note card.
pub(super) struct StickyNoteCardHandlers {
    pub(super) on_toggle_pin: NoteActionFn,
    pub(super) on_delete: NoteActionFn,
}

/// Renders one airy sticky-note card with subtle pinned accent bar and lightweight hover icons.
pub(super) fn render_sticky_note_card(
    note: &StickyNote,
    handlers: StickyNoteCardHandlers,
    cx: &App,
) -> impl IntoElement + use<> {
    let raw_id = note.id();
    let id_hash = stable_id_hash(raw_id);
    let pin_id = ("sn-pin", id_hash);
    let del_id = ("sn-del", id_hash);
    let card_id = ("sn-card", id_hash);
    let group_name = SharedString::from(format!("sn-grp-{raw_id}"));

    let pinned = note.pinned();
    let is_dark = cx.theme().is_dark();
    let accent = sticky_note_accent(is_dark);
    let card_bg = if is_dark {
        cx.theme().secondary
    } else {
        cx.theme().background
    };
    let hover_border = if pinned {
        accent.opacity(if is_dark { 0.36 } else { 0.30 })
    } else {
        cx.theme().border
    };
    let border = if pinned {
        accent.opacity(if is_dark { 0.24 } else { 0.20 })
    } else {
        cx.theme().border.opacity(0.65)
    };
    let text_color = cx.theme().foreground.opacity(0.88);
    let muted = cx.theme().muted_foreground;
    let danger = cx.theme().danger;
    let text = note.text().to_owned();

    let mut pin_btn = div()
        .id(pin_id)
        .w(px(24.0))
        .h(px(24.0))
        .flex_shrink_0()
        .rounded_full()
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_color(if pinned { accent } else { muted.opacity(0.36) })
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
                "取消贴一贴"
            } else {
                "贴到刘海"
            })
            .build(window, cx)
        })
        .on_click(handlers.on_toggle_pin)
        .child(Icon::new(IconName::Pin).size(px(13.0)));
    if !pinned {
        pin_btn = pin_btn.group_hover(group_name.clone(), move |s| s.text_color(muted));
    }

    let delete_btn = div()
        .id(del_id)
        .w(px(24.0))
        .h(px(24.0))
        .flex_shrink_0()
        .rounded_full()
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_color(muted.opacity(0.32))
        .group_hover(group_name.clone(), move |s| {
            s.text_color(muted.opacity(0.85))
        })
        .hover(move |s| s.bg(danger.opacity(0.12)).text_color(danger))
        .active(move |s| s.bg(danger.opacity(0.20)).text_color(danger))
        .tooltip(|window, cx| Tooltip::new("删除").build(window, cx))
        .on_click(handlers.on_delete)
        .child(Icon::new(IconName::Trash).size(px(13.0)));

    let actions = h_flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(pin_btn)
        .child(delete_btn);

    let mut card = h_flex()
        .id(card_id)
        .group(group_name)
        .relative()
        .w_full()
        .items_start()
        .justify_between()
        .gap_2()
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(border)
        .bg(card_bg)
        .hover(move |s| s.border_color(hover_border));

    if pinned {
        card = card.child(
            div()
                .absolute()
                .left_0()
                .top(px(9.0))
                .bottom(px(9.0))
                .w(px(3.0))
                .rounded_r_full()
                .bg(accent),
        );
    }

    card.child(
        div()
            .flex_1()
            .min_w_0()
            .pt(px(2.5))
            .text_size(px(13.0))
            .line_height(px(18.85))
            .font_weight(FontWeight::NORMAL)
            .text_color(text_color)
            .whitespace_normal()
            .child(text),
    )
    .child(actions)
}

fn stable_id_hash(id: &str) -> usize {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish() as usize
}
