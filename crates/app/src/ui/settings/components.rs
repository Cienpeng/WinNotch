use core_state::{AppCommand, EventBus, FeatureId};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, WindowControlArea, div, px, rgba,
};

pub(super) use super::controls::{
    calm_checkbox, ghost_trash_button, mode_select, scale_spinbox, soft_action_button,
    toggle_switch,
};
use super::dispatch_command;
use super::palette::{
    card_shadow, card_surface, danger_colors, icon_charcoal, icon_muted, icon_tile_bg,
    usage_badge_colors,
};

/// Shared height of the borderless draggable top bar across both panes of `settings_win`.
pub(super) const SETTINGS_HEADER_HEIGHT: f32 = 44.0;

/// Right-pane header strip combining an invisible drag handle with minimal Minimize/Close buttons.
pub(super) fn window_header_bar(on_close: impl Fn() + 'static, cx: &App) -> impl IntoElement {
    let is_dark = cx.theme().is_dark();
    let (_, _, danger_fg) = danger_colors(is_dark);
    h_flex()
        .w_full()
        .h(px(SETTINGS_HEADER_HEIGHT))
        .flex_shrink_0()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag),
        )
        .child(
            h_flex()
                .items_center()
                .gap_1()
                .pr_2()
                .child(
                    div()
                        .id("settings-win-minimize")
                        .w(px(30.0))
                        .h(px(28.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(cx.theme().muted_foreground)
                        .hover(|s| {
                            s.bg(cx.theme().secondary_hover)
                                .text_color(cx.theme().foreground)
                        })
                        .active(|s| s.bg(cx.theme().secondary_active))
                        .on_click(|_, window, _| window.minimize_window())
                        .child(Icon::new(IconName::WindowMinimize).size(px(13.0))),
                )
                .child(
                    div()
                        .id("settings-win-close")
                        .w(px(30.0))
                        .h(px(28.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(cx.theme().muted_foreground)
                        .hover(move |s| s.bg(rgba(0xEF44_441A)).text_color(danger_fg))
                        .active(move |s| s.bg(rgba(0xEF44_4429)).text_color(danger_fg))
                        .on_click(move |_, _, _| on_close())
                        .child(Icon::new(IconName::WindowClose).size(px(13.0))),
                ),
        )
}

/// Elevated white/dark grouped card container with soft shadow (no internal dividers).
pub(super) fn section_card(cx: &App) -> gpui_kit::Div {
    let is_dark = cx.theme().is_dark();
    let (card_bg, card_border) = card_surface(is_dark);
    v_flex()
        .w_full()
        .rounded(px(16.0))
        .bg(card_bg)
        .border_1()
        .border_color(card_border)
        .shadow(card_shadow(is_dark))
        .px_4()
        .py_3()
        .gap_3()
}

/// Standard two-column settings row (minimal `title` on the left, `control` on the right).
pub(super) fn setting_row(
    title: impl Into<SharedString>,
    control: AnyElement,
    cx: &App,
) -> impl IntoElement {
    h_flex()
        .w_full()
        .min_h(px(28.0))
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().foreground)
                .child(title.into()),
        )
        .child(div().flex_shrink_0().child(control))
}

/// Unified storage usage row: `占用` on left, preserved soft-red pill + ghost trash icon on right.
pub(super) fn usage_row(
    button_id: &'static str,
    meta: String,
    cx: &App,
    on_clear: impl Fn() + 'static,
) -> AnyElement {
    let is_dark = cx.theme().is_dark();
    let (badge_bg, badge_fg) = usage_badge_colors(is_dark);
    h_flex()
        .w_full()
        .min_h(px(28.0))
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().foreground)
                .child("占用"),
        )
        .child(
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap_1p5()
                .child(
                    div()
                        .h(px(22.0))
                        .px_2()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(badge_bg)
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(badge_fg)
                        .child(meta),
                )
                .child(ghost_trash_button(
                    button_id,
                    true,
                    Some("清理缓存"),
                    Some(Box::new(move |_, _| on_clear())),
                    cx,
                )),
        )
        .into_any_element()
}

/// Borderless low-saturation status pill tone.
#[derive(Clone, Copy)]
pub(super) enum BadgeTone {
    Success,
    Warning,
    Danger,
    Neutral,
}

/// Minimal `22px` borderless low-saturation status pill (`11.5px` text).
pub(super) fn status_badge(
    label: impl Into<SharedString>,
    tone: BadgeTone,
    cx: &App,
) -> AnyElement {
    let is_dark = cx.theme().is_dark();
    let (bg, fg) = match (tone, is_dark) {
        (BadgeTone::Success, false) => (rgba(0x10B9_811A), rgba(0x0478_57FF)),
        (BadgeTone::Success, true) => (rgba(0x10B9_8126), rgba(0x34D3_99FF)),
        (BadgeTone::Warning, false) => (rgba(0xF59E_0B1A), rgba(0xB453_09FF)),
        (BadgeTone::Warning, true) => (rgba(0xF59E_0B26), rgba(0xFBBF_24FF)),
        (BadgeTone::Danger, false) => (rgba(0xEF44_441A), rgba(0xDC26_26FF)),
        (BadgeTone::Danger, true) => (rgba(0xEF44_4429), rgba(0xF871_71FF)),
        (BadgeTone::Neutral, false) => (rgba(0x0F17_2A0A), rgba(0x7171_7AFF)),
        (BadgeTone::Neutral, true) => (rgba(0xFFFF_FF0D), rgba(0x7171_7AFF)),
    };
    div()
        .h(px(22.0))
        .px(px(8.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .child(label.into())
        .into_any_element()
}

/// Standard header row for a feature module card (lightweight `28×28` icon tile + title + switch).
pub(super) fn feature_card_header(
    switch_id: &'static str,
    icon: impl Into<Icon>,
    feature: FeatureId,
    enabled: bool,
    event_bus: &EventBus,
    cx: &App,
) -> impl IntoElement {
    let is_dark = cx.theme().is_dark();
    let bus = event_bus.clone();
    let icon_fg = if enabled {
        icon_charcoal(is_dark)
    } else {
        icon_muted(is_dark)
    };
    h_flex()
        .w_full()
        .min_h(px(30.0))
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(28.0))
                        .h(px(28.0))
                        .flex_shrink_0()
                        .rounded(px(9.0))
                        .bg(icon_tile_bg(is_dark))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(icon).size(px(15.5)).text_color(icon_fg)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(cx.theme().foreground)
                        .child(feature.label()),
                ),
        )
        .child(toggle_switch(switch_id, enabled, false, cx, move |next| {
            dispatch_command(
                &bus,
                AppCommand::SetFeatureEnabled {
                    feature,
                    enabled: next,
                },
            );
        }))
}

/// Minimal single-line page heading placed at the top of each settings route.
pub(super) fn page_header(title: &'static str, cx: &App) -> impl IntoElement {
    div()
        .w_full()
        .text_base()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().foreground)
        .child(title)
}
