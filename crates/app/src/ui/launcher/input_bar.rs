use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, BoxShadow, Entity, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Pixels, SharedString, Styled as _, Window, div, point, px, rgba,
    transparent_black,
};
use launcher::CalcResult;

use crate::theme::{LAUNCHER_CAPSULE_HEIGHT, LAUNCHER_SHADOW_BLUR, LAUNCHER_SHADOW_OFFSET_Y};

const TEXT_PRIMARY: u32 = 0x0F17_2AFF;
const TEXT_MUTED: u32 = 0x6474_8BFF;
const TEXT_HINT: u32 = 0x4755_69FF;

const INPUT_FONT_SIZE: f32 = 16.0;
const INPUT_LINE_HEIGHT_RATIO: f32 = 1.25;
const CAPSULE_PAD_X: f32 = 20.0;
const CAPSULE_GAP: f32 = 12.0;
const SEARCH_ICON_SIZE: f32 = 18.0;
const HINT_GAP: f32 = 4.0;
const HINT_PAD_X: f32 = 10.0;
const HINT_PAD_Y: f32 = 4.0;
const HINT_FONT_SIZE: f32 = 12.0;
const HINT_LINE_HEIGHT: f32 = 15.0;
const HINT_KBD_FONT_SIZE: f32 = 11.0;

fn input_line_height(font_size: f32) -> f32 {
    font_size * INPUT_LINE_HEIGHT_RATIO
}

/// Returns the restrained two-layer floating shadow for light-theme launcher cards.
pub(super) fn launcher_card_shadow(ui_scale: f32) -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(0x0F17_2A1C).into(),
            offset: point(px(0.0), px(LAUNCHER_SHADOW_OFFSET_Y * ui_scale)),
            blur_radius: px(LAUNCHER_SHADOW_BLUR * ui_scale),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(0x0F17_2A10).into(),
            offset: point(px(0.0), px(1.5 * ui_scale)),
            blur_radius: px(2.5 * ui_scale),
            spread_radius: px(0.0),
            inset: false,
        },
    ]
}

/// Caches shaped inline-calc query width so `shape_line` only runs when text or font size changes.
#[derive(Default)]
pub(super) struct GhostWidthCache {
    query: String,
    font_bits: u32,
    width: Pixels,
}

impl GhostWidthCache {
    fn measure(&mut self, query_text: &str, font_size_f32: f32, window: &Window) -> Pixels {
        let bits = font_size_f32.to_bits();
        if self.query == query_text && self.font_bits == bits {
            return self.width;
        }
        let font_size = px(font_size_f32);
        let mut style = window.text_style();
        style.font_size = font_size.into();
        style.color = rgba(TEXT_PRIMARY).into();
        let run = style.to_run(query_text.len());
        let width = window
            .text_system()
            .shape_line(
                SharedString::from(query_text.to_owned()),
                font_size,
                &[run],
                None,
            )
            .width();
        self.query.clear();
        self.query.push_str(query_text);
        self.font_bits = bits;
        self.width = width;
        width
    }
}

/// Renders the standalone full-pill capsule search bar with inline math Ghost Text.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_input_bar(
    query_input: &Entity<InputState>,
    query_text: &str,
    calc_result: Option<&CalcResult>,
    user_selected_list: bool,
    ghost_cache: &mut GhostWidthCache,
    ui_scale: f32,
    window: &Window,
    cx: &App,
) -> impl IntoElement + use<> {
    let is_dark = cx.theme().is_dark();
    let card_bg: Hsla = if is_dark {
        cx.theme().popover.opacity(0.96)
    } else {
        rgba(0xFFFF_FFF2).into()
    };
    let card_border: Hsla = if is_dark {
        cx.theme().border
    } else {
        rgba(0x0F17_2A1A).into()
    };
    let text_primary: Hsla = if is_dark {
        cx.theme().foreground
    } else {
        rgba(TEXT_PRIMARY).into()
    };
    let text_muted: Hsla = if is_dark {
        cx.theme().muted_foreground
    } else {
        rgba(TEXT_MUTED).into()
    };
    let text_hint: Hsla = if is_dark {
        cx.theme().muted_foreground
    } else {
        rgba(TEXT_HINT).into()
    };
    let hint_bg: Hsla = if is_dark {
        cx.theme().secondary
    } else {
        rgba(0x0F17_2A0D).into()
    };
    let hint_border: Hsla = if is_dark {
        cx.theme().border
    } else {
        rgba(0x0F17_2A14).into()
    };

    let font_size_f32 = INPUT_FONT_SIZE * ui_scale;
    let font_size = px(font_size_f32);
    let line_height = px(input_line_height(font_size_f32));

    let ghost_overlay = calc_result.filter(|_| !query_text.is_empty()).map(|calc| {
        let text_width = ghost_cache.measure(query_text, font_size_f32, window);

        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(text_width)
            .flex()
            .items_center()
            .bg(transparent_black())
            .text_size(font_size)
            .line_height(line_height)
            .text_color(text_muted)
            .whitespace_nowrap()
            .child(format!(" = {}", calc.formatted()))
    });

    let right_hint = (calc_result.is_some() && !user_selected_list).then(|| {
        h_flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(HINT_GAP * ui_scale))
            .px(px(HINT_PAD_X * ui_scale))
            .py(px(HINT_PAD_Y * ui_scale))
            .rounded_full()
            .bg(hint_bg)
            .border_1()
            .border_color(hint_border)
            .text_size(px(HINT_FONT_SIZE * ui_scale))
            .line_height(px(HINT_LINE_HEIGHT * ui_scale))
            .text_color(text_hint)
            .child(Kbd::label("Enter").text_size(px(HINT_KBD_FONT_SIZE * ui_scale)))
            .child("复制结果")
    });

    h_flex()
        .w_full()
        .h(px(LAUNCHER_CAPSULE_HEIGHT * ui_scale))
        .flex_shrink_0()
        .items_center()
        .gap(px(CAPSULE_GAP * ui_scale))
        .px(px(CAPSULE_PAD_X * ui_scale))
        .rounded_full()
        .overflow_hidden()
        .bg(card_bg)
        .text_color(text_primary)
        .border_1()
        .border_color(card_border)
        .shadow(launcher_card_shadow(ui_scale))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            Icon::new(IconName::Search)
                .size(px(SEARCH_ICON_SIZE * ui_scale))
                .flex_shrink_0()
                .text_color(text_muted),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .bg(transparent_black())
                .border_0()
                .shadow_none()
                .rounded_none()
                .p_0()
                .overflow_hidden()
                .child(
                    Input::new(query_input)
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
                        .line_height(line_height)
                        .text_size(font_size)
                        .text_color(text_primary),
                )
                .when_some(ghost_overlay, |el, ghost| el.child(ghost)),
        )
        .when_some(right_hint, |el, hint| el.child(hint))
}

#[cfg(test)]
#[path = "../../../../../tests/app/ui/launcher/input_bar_tests.rs"]
mod tests;
