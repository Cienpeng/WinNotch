use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, v_flex};
use gpui_kit::{
    App, ClickEvent, InteractiveElement as _, IntoElement, MouseButton, ObjectFit,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Window, div, img, px,
};
use sticker_board::StickerItem;

use crate::theme::sticky_note_accent;
use crate::ui::image_cache::CachedImage;

pub(super) type StickerActionFn = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Callbacks attached to a single Sticker Board thumbnail card.
pub(super) struct StickerCardHandlers {
    pub(super) on_toggle: StickerActionFn,
    pub(super) on_delete: StickerActionFn,
}

/// Renders one airy pure-white 2-column sticker card with active floating indicator and hover trash.
pub(super) fn render_sticker_card(
    item: &StickerItem,
    thumbnail: Option<CachedImage>,
    is_floating: bool,
    handlers: StickerCardHandlers,
    cx: &App,
) -> impl IntoElement + use<> {
    let raw_id = &item.id;
    let id_hash = stable_id_hash(raw_id);
    let card_id = ("st-card", id_hash);
    let del_id = ("st-del", id_hash);
    let group_name = SharedString::from(format!("st-grp-{raw_id}"));

    let is_dark = cx.theme().is_dark();
    let accent = sticky_note_accent(is_dark);
    let card_bg = if is_dark {
        cx.theme().secondary.opacity(0.72)
    } else {
        cx.theme().background
    };
    let border = if is_floating {
        accent.opacity(if is_dark { 0.72 } else { 0.65 })
    } else {
        cx.theme().border.opacity(0.65)
    };
    let hover_border = if is_floating {
        accent
    } else {
        cx.theme().border
    };
    let muted = cx.theme().muted_foreground;
    let danger = cx.theme().danger;
    let badge_bg = if is_dark {
        cx.theme().background.opacity(0.90)
    } else {
        cx.theme().background.opacity(0.95)
    };
    let badge_border = cx.theme().border.opacity(0.75);
    let badge_hover_bg = badge_bg.blend(danger.opacity(if is_dark { 0.28 } else { 0.16 }));
    let badge_active_bg = badge_bg.blend(danger.opacity(if is_dark { 0.38 } else { 0.26 }));
    let badge_hover_border = danger.opacity(if is_dark { 0.48 } else { 0.38 });
    let badge_active_border = danger.opacity(0.55);
    let tooltip_label =
        SharedString::from(format!("{} · {}", item.label(), item.resolution_label()));

    let preview = if let Some(image) = thumbnail {
        img(image.to_source())
            .size_full()
            .object_fit(ObjectFit::Contain)
            .with_fallback(move || {
                Icon::new(IconName::Images)
                    .size_5()
                    .text_color(muted.opacity(0.5))
                    .into_any_element()
            })
            .into_any_element()
    } else {
        Icon::new(IconName::Images)
            .size_5()
            .text_color(muted.opacity(0.45))
            .into_any_element()
    };

    let del_btn = div()
        .id(del_id)
        .absolute()
        .top(px(5.0))
        .right(px(5.0))
        .w(px(22.0))
        .h(px(22.0))
        .rounded_full()
        .bg(badge_bg)
        .border_1()
        .border_color(badge_border)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .opacity(0.0)
        .text_color(muted)
        .group_hover(group_name.clone(), |s| s.opacity(1.0))
        .hover(move |s| {
            s.bg(badge_hover_bg)
                .border_color(badge_hover_border)
                .text_color(danger)
                .opacity(1.0)
        })
        .active(move |s| {
            s.bg(badge_active_bg)
                .border_color(badge_active_border)
                .text_color(danger)
                .opacity(1.0)
        })
        .tooltip(|window, cx| Tooltip::new("移除").build(window, cx))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(handlers.on_delete)
        .child(Icon::new(IconName::Trash).size(px(12.0)));

    let mut card = v_flex()
        .id(card_id)
        .group(group_name)
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(116.0))
        .p(px(6.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(border)
        .bg(card_bg)
        .cursor_pointer()
        .overflow_hidden()
        .items_center()
        .justify_center()
        .hover(move |s| s.border_color(hover_border))
        .tooltip(move |window, cx| Tooltip::new(tooltip_label.clone()).build(window, cx))
        .on_click(handlers.on_toggle)
        .child(preview)
        .child(del_btn);

    if is_floating {
        card = card.child(
            div()
                .absolute()
                .top(px(7.0))
                .left(px(7.0))
                .w(px(7.0))
                .h(px(7.0))
                .rounded_full()
                .bg(accent),
        );
    }

    card
}

fn stable_id_hash(id: &str) -> usize {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish() as usize
}
