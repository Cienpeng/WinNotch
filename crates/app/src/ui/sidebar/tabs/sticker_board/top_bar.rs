use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex};
use gpui_kit::{
    App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px,
};

use super::super::{ToolbarButtonTone, render_toolbar_icon_button};
use crate::theme::sticky_note_accent;

/// Renders the compact rounded-full top action pill with an independent clear button on the right.
pub(super) fn render_top_bar(
    is_empty: bool,
    status_hint: Option<&SharedString>,
    on_paste: impl Fn(&mut App) + 'static,
    on_clear: impl Fn(&mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let is_dark = cx.theme().is_dark();
    let accent = sticky_note_accent(is_dark);
    let card_bg = if is_dark {
        cx.theme().secondary
    } else {
        cx.theme().background
    };
    let border = cx.theme().border.opacity(0.75);
    let muted = cx.theme().muted_foreground;
    let can_clear = !is_empty;

    let paste_btn = h_flex()
        .id("st-paste-btn")
        .h(px(28.0))
        .px_2p5()
        .flex_shrink_0()
        .rounded_full()
        .cursor_pointer()
        .items_center()
        .gap_1p5()
        .bg(accent.opacity(if is_dark { 0.18 } else { 0.10 }))
        .text_color(accent)
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .hover(move |s| s.bg(accent.opacity(if is_dark { 0.28 } else { 0.18 })))
        .active(move |s| s.bg(accent.opacity(if is_dark { 0.36 } else { 0.24 })))
        .on_click(move |_, _, cx| on_paste(cx))
        .child(Icon::new(IconName::ClipboardPaste).size(px(13.0)))
        .child("粘贴截图");

    let right_label = if let Some(hint) = status_hint {
        div()
            .flex_1()
            .min_w_0()
            .text_right()
            .text_size(px(11.0))
            .text_color(muted)
            .truncate()
            .child(hint.clone())
    } else {
        div()
            .flex_1()
            .min_w_0()
            .text_right()
            .text_size(px(11.0))
            .text_color(muted.opacity(0.75))
            .truncate()
            .child(if is_empty { "拖入图片" } else { "Ctrl+V" })
    };

    let action_pill = h_flex()
        .flex_1()
        .min_w_0()
        .h(px(36.0))
        .items_center()
        .justify_between()
        .gap_1p5()
        .pl(px(4.0))
        .pr(px(12.0))
        .rounded_full()
        .bg(card_bg)
        .border_1()
        .border_color(border)
        .child(paste_btn)
        .child(right_label);

    let clear_btn = render_toolbar_icon_button(
        "st-clear-all",
        IconName::Trash,
        36.0,
        14.0,
        can_clear,
        false,
        ToolbarButtonTone::Danger,
        "清空贴图板",
        can_clear.then(|| {
            Box::new(
                move |_: &gpui_kit::ClickEvent, _: &mut gpui_kit::Window, cx: &mut App| {
                    on_clear(cx);
                },
            ) as Box<dyn Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut App)>
        }),
        cx,
    );

    h_flex()
        .w_full()
        .flex_shrink_0()
        .items_center()
        .gap_2()
        .child(action_pill)
        .child(clear_btn)
}
