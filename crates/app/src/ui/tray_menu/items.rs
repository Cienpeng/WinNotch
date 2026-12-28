use core_state::UiScale;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, BoxShadow, ClickEvent, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    point, px, rgba, transparent_black,
};

pub(super) const ROW_HEIGHT: f32 = 32.0;
pub(super) const CARD_PADDING: f32 = 6.0;
pub(super) const ROW_GAP: f32 = 2.0;

// Dedicated crisp white rounded popup palette (independent of Settings/Sidebar dark mode).
pub(super) const SURFACE_BG: u32 = 0xFFFF_FFFF;
pub(super) const SURFACE_BORDER: u32 = 0x0F17_2A18;
const TEXT_PRIMARY: u32 = 0x1818_1BFF;
const TEXT_SECONDARY: u32 = 0x7171_7AFF;
const TEXT_DISABLED: u32 = 0xA1A1_AAFF;
const ICON_MUTED: u32 = 0x5252_5BFF;
const ROW_HOVER_BG: u32 = 0xF4F4_F5FF;
const ROW_ACTIVE_BG: u32 = 0xEEF2_FFFF;
const ACCENT_COLOR: u32 = 0x2563_EBFF;
const DIVIDER_COLOR: u32 = 0x0F17_2A12;
const STEPPER_BG: u32 = 0xF4F4_F5FF;
const STEPPER_BORDER: u32 = 0xE4E4_E7FF;
const STEPPER_HOVER_BG: u32 = 0xE4E4_E7FF;
const DANGER_TEXT: u32 = 0xDC26_26FF;
const DANGER_HOVER_BG: u32 = 0xFEE2_E2FF;

pub(super) fn popup_card_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(0x0F17_2A24).into(),
            offset: point(px(0.0), px(4.0)),
            blur_radius: px(6.0),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(0x0F17_2A12).into(),
            offset: point(px(0.0), px(1.5)),
            blur_radius: px(2.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ]
}

pub(super) fn menu_divider() -> impl IntoElement {
    div()
        .w_full()
        .h(px(1.0))
        .my(px(4.0))
        .bg(rgba(DIVIDER_COLOR))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn submenu_trigger_row(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    current_value: &'static str,
    active: bool,
    submenu_on_right: bool,
    on_hover: impl Fn(&bool, &mut Window, &mut App) + 'static,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let chevron = if submenu_on_right {
        IconName::ChevronRight
    } else {
        IconName::ChevronLeft
    };
    let row_bg: Hsla = if active {
        rgba(ROW_ACTIVE_BG).into()
    } else {
        transparent_black()
    };

    h_flex()
        .id(id)
        .w_full()
        .h(px(ROW_HEIGHT))
        .px(px(10.0))
        .rounded(px(7.0))
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .bg(row_bg)
        .cursor_pointer()
        .hover(|s| s.bg(rgba(ROW_HOVER_BG)))
        .on_hover(on_hover)
        .on_click(on_click)
        .child(
            h_flex()
                .items_center()
                .gap(px(8.0))
                .child(Icon::new(icon).size(px(14.0)).text_color(if active {
                    rgba(ACCENT_COLOR)
                } else {
                    rgba(ICON_MUTED)
                }))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(TEXT_PRIMARY))
                        .child(label),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgba(TEXT_SECONDARY))
                        .child(current_value),
                )
                .child(
                    Icon::new(chevron)
                        .size(px(13.0))
                        .text_color(rgba(TEXT_SECONDARY)),
                ),
        )
}

pub(super) fn scale_stepper_row(
    scale: UiScale,
    can_dec: bool,
    can_inc: bool,
    on_hover: impl Fn(&bool, &mut Window, &mut App) + 'static,
    on_dec: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_inc: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    h_flex()
        .id("tray-row-scale")
        .w_full()
        .h(px(ROW_HEIGHT))
        .px(px(10.0))
        .rounded(px(7.0))
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .on_hover(on_hover)
        .child(
            h_flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    Icon::new(IconName::Scaling)
                        .size(px(14.0))
                        .text_color(rgba(ICON_MUTED)),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(TEXT_PRIMARY))
                        .child("界面缩放"),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .h(px(24.0))
                .rounded(px(6.0))
                .bg(rgba(STEPPER_BG))
                .border_1()
                .border_color(rgba(STEPPER_BORDER))
                .overflow_hidden()
                .child(
                    div()
                        .id("tray-scale-dec")
                        .w(px(22.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(if can_dec {
                            rgba(TEXT_PRIMARY)
                        } else {
                            rgba(TEXT_DISABLED)
                        })
                        .when(can_dec, |el| {
                            el.cursor_pointer()
                                .hover(|s| s.bg(rgba(STEPPER_HOVER_BG)))
                                .on_click(on_dec)
                        })
                        .child(Icon::new(IconName::Minus).size(px(11.0))),
                )
                .child(
                    div()
                        .min_w(px(38.0))
                        .px(px(4.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(TEXT_PRIMARY))
                        .child(scale.label()),
                )
                .child(
                    div()
                        .id("tray-scale-inc")
                        .w(px(22.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(if can_inc {
                            rgba(TEXT_PRIMARY)
                        } else {
                            rgba(TEXT_DISABLED)
                        })
                        .when(can_inc, |el| {
                            el.cursor_pointer()
                                .hover(|s| s.bg(rgba(STEPPER_HOVER_BG)))
                                .on_click(on_inc)
                        })
                        .child(Icon::new(IconName::Plus).size(px(11.0))),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn action_row(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    shortcut: Option<String>,
    enabled: bool,
    danger: bool,
    on_hover: impl Fn(&bool, &mut Window, &mut App) + 'static,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let fg = if !enabled {
        rgba(TEXT_DISABLED)
    } else if danger {
        rgba(DANGER_TEXT)
    } else {
        rgba(TEXT_PRIMARY)
    };
    let icon_fg = if !enabled {
        rgba(TEXT_DISABLED)
    } else if danger {
        rgba(DANGER_TEXT)
    } else {
        rgba(ICON_MUTED)
    };

    h_flex()
        .id(id)
        .w_full()
        .h(px(ROW_HEIGHT))
        .px(px(10.0))
        .rounded(px(7.0))
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .on_hover(on_hover)
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(move |s| {
                    if danger {
                        s.bg(rgba(DANGER_HOVER_BG))
                    } else {
                        s.bg(rgba(ROW_HOVER_BG))
                    }
                })
                .on_click(on_click)
        })
        .child(
            h_flex()
                .items_center()
                .gap(px(8.0))
                .child(Icon::new(icon).size(px(14.0)).text_color(icon_fg))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .child(label),
                ),
        )
        .when_some(shortcut, |el, hint| {
            el.child(
                div()
                    .text_size(px(11.0))
                    .text_color(if enabled {
                        rgba(TEXT_SECONDARY)
                    } else {
                        rgba(TEXT_DISABLED)
                    })
                    .child(hint),
            )
        })
}

pub(super) fn submenu_item(
    id: SharedString,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    h_flex()
        .id(id)
        .w_full()
        .h(px(30.0))
        .px(px(9.0))
        .rounded(px(6.0))
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .bg(if active {
            rgba(ROW_ACTIVE_BG).into()
        } else {
            transparent_black()
        })
        .cursor_pointer()
        .hover(|s| s.bg(rgba(ROW_HOVER_BG)))
        .on_click(on_click)
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active {
                    rgba(ACCENT_COLOR)
                } else {
                    rgba(TEXT_PRIMARY)
                })
                .child(label),
        )
        .child(if active {
            Icon::new(IconName::Check)
                .size(px(13.0))
                .text_color(rgba(ACCENT_COLOR))
                .into_any_element()
        } else {
            div().w(px(13.0)).into_any_element()
        })
        .into_any_element()
}
