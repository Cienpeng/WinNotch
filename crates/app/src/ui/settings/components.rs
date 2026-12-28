use core_state::{AppCommand, EventBus, FeatureId};
use gpui_kit::base::{NumberInput as BaseNumberInput, StepAction};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::Select;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Entity, Focusable as _, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, TextAlign,
    Window, WindowControlArea, div, px,
};

use super::{ModeSelectState, dispatch_command};

/// Shared height of the borderless draggable top bar across both panes of `settings_win`.
pub(super) const SETTINGS_HEADER_HEIGHT: f32 = 44.0;

/// Right-pane header strip combining an invisible drag handle with minimal Minimize/Close buttons.
pub(super) fn window_header_bar(on_close: impl Fn() + 'static, cx: &App) -> impl IntoElement {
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
                        .rounded(cx.theme().radius)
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
                        .rounded(cx.theme().radius)
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(cx.theme().muted_foreground)
                        .hover(|s| {
                            s.bg(cx.theme().danger.opacity(0.14))
                                .text_color(cx.theme().danger)
                        })
                        .active(|s| {
                            s.bg(cx.theme().danger.opacity(0.24))
                                .text_color(cx.theme().danger)
                        })
                        .on_click(move |_, _, _| on_close())
                        .child(Icon::new(IconName::WindowClose).size(px(13.0))),
                ),
        )
}

/// Elevated card container used across Settings Center sections (no internal dividers).
pub(super) fn section_card(cx: &App) -> gpui_kit::Div {
    let card_bg = if cx.theme().is_dark() {
        cx.theme().group_box
    } else {
        cx.theme().background
    };
    v_flex()
        .w_full()
        .rounded(cx.theme().radius_lg)
        .bg(card_bg)
        .border_1()
        .border_color(cx.theme().border)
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

/// Unified storage usage row: `占用` on left, soft-red pill + trash icon button on right.
pub(super) fn usage_row(
    button_id: &'static str,
    meta: String,
    cx: &App,
    on_clear: impl Fn() + 'static,
) -> AnyElement {
    h_flex()
        .w_full()
        .min_h(px(26.0))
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
                        .px_2()
                        .py(px(2.0))
                        .rounded_full()
                        .bg(cx.theme().danger.opacity(0.12))
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(cx.theme().danger)
                        .child(meta),
                )
                .child(
                    div()
                        .id(button_id)
                        .w(px(26.0))
                        .h(px(26.0))
                        .rounded(cx.theme().radius)
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(14.0))
                        .text_color(cx.theme().muted_foreground)
                        .hover(|s| {
                            s.bg(cx.theme().danger.opacity(0.12))
                                .text_color(cx.theme().danger)
                        })
                        .active(|s| {
                            s.bg(cx.theme().danger.opacity(0.20))
                                .text_color(cx.theme().danger)
                        })
                        .on_click(move |_, _, _| on_clear())
                        .child(gpui_kit::assets::IconName::Trash),
                ),
        )
        .into_any_element()
}

/// Compact semantic toggle switch wrapping `gpui_kit::component::switch::Switch`.
pub(super) fn toggle_switch(
    id: impl Into<gpui_kit::ElementId>,
    checked: bool,
    disabled: bool,
    on_toggle: impl Fn(bool) + 'static,
) -> impl IntoElement {
    Switch::new(id)
        .small()
        .checked(checked)
        .disabled(disabled)
        .on_change(move |next, _, _| on_toggle(*next))
}

/// Numeric spinbox with keyboard editing and right-aligned stacked Up/Down arrows.
pub(super) fn scale_spinbox(
    state: &Entity<InputState>,
    on_step: impl Fn(StepAction, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let bg = cx.theme().input_background();
    let border_color = if focused {
        cx.theme().ring
    } else {
        cx.theme().input
    };
    let divider_color = cx.theme().border;
    let btn_fg = cx.theme().secondary_foreground;
    let btn_hover = cx.theme().input.opacity(0.45);
    let btn_active = cx.theme().input.opacity(0.65);
    let btn_disabled_fg = cx.theme().muted_foreground.opacity(0.45);
    let inner_radius = (cx.theme().radius - px(1.0)).max(px(0.0));

    let content = BaseNumberInput::new(state)
        .controls_right()
        .accessibility_label("界面缩放")
        .on_step(on_step)
        .size_full()
        .input(
            Input::new(state)
                .appearance(false)
                .xsmall()
                .h_full()
                .gap_0()
                .rounded_none()
                .text_align(TextAlign::Center),
        )
        .increment_button(move |btn| {
            btn.accessibility_label("放大")
                .w(px(24.0))
                .flex()
                .items_center()
                .justify_center()
                .border_l_1()
                .border_b_1()
                .border_color(divider_color)
                .rounded_tr(inner_radius)
                .text_color(btn_fg)
                .hover(move |s| s.bg(btn_hover))
                .active(move |s| s.bg(btn_active))
                .styles(|styles| styles.disabled(|s| s.text_color(btn_disabled_fg)))
                .child(Icon::new(IconName::ChevronUp).size(px(11.0)))
        })
        .decrement_button(move |btn| {
            btn.accessibility_label("缩小")
                .w(px(24.0))
                .flex()
                .items_center()
                .justify_center()
                .border_l_1()
                .border_color(divider_color)
                .rounded_br(inner_radius)
                .text_color(btn_fg)
                .hover(move |s| s.bg(btn_hover))
                .active(move |s| s.bg(btn_active))
                .styles(|styles| styles.disabled(|s| s.text_color(btn_disabled_fg)))
                .child(Icon::new(IconName::ChevronDown).size(px(11.0)))
        });

    div()
        .w(px(96.0))
        .h(px(28.0))
        .flex_shrink_0()
        .rounded(cx.theme().radius)
        .bg(bg)
        .border_1()
        .border_color(border_color)
        .when(focused, |el| el.border_color(cx.theme().ring))
        .child(content)
}

/// Compact click-to-select dropdown built on `gpui_kit::component::select::Select`.
pub(super) fn mode_select<T: Copy + PartialEq + 'static>(
    id: &'static str,
    accessibility_label: &'static str,
    state: &Entity<ModeSelectState<T>>,
) -> impl IntoElement {
    Select::new(state)
        .id(id)
        .small()
        .accessibility_label(accessibility_label)
        .w(px(136.0))
        .h(px(28.0))
}

/// Compact status pill badge styled with semantic theme roles.
#[derive(Clone, Copy)]
pub(super) enum BadgeTone {
    Success,
    Warning,
    Danger,
    Neutral,
}

pub(super) fn status_badge(
    label: impl Into<SharedString>,
    tone: BadgeTone,
    cx: &App,
) -> AnyElement {
    let (bg, fg, border) = match tone {
        BadgeTone::Success => (
            cx.theme().success.opacity(0.14),
            cx.theme().success,
            cx.theme().success.opacity(0.32),
        ),
        BadgeTone::Warning => (
            cx.theme().warning.opacity(0.14),
            cx.theme().warning,
            cx.theme().warning.opacity(0.32),
        ),
        BadgeTone::Danger => (
            cx.theme().danger.opacity(0.14),
            cx.theme().danger,
            cx.theme().danger.opacity(0.32),
        ),
        BadgeTone::Neutral => (
            cx.theme().muted,
            cx.theme().muted_foreground,
            cx.theme().border,
        ),
    };
    div()
        .px_2()
        .py(px(2.0))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .child(label.into())
        .into_any_element()
}

/// Standard header row for a feature module card (icon badge + feature title + master switch).
pub(super) fn feature_card_header(
    switch_id: &'static str,
    icon: impl Into<Icon>,
    feature: FeatureId,
    enabled: bool,
    event_bus: &EventBus,
    cx: &App,
) -> impl IntoElement {
    let bus = event_bus.clone();
    h_flex()
        .w_full()
        .min_h(px(32.0))
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .w(px(30.0))
                        .h(px(30.0))
                        .flex_shrink_0()
                        .rounded(cx.theme().radius)
                        .bg(cx.theme().secondary)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(icon).size_4().text_color(if enabled {
                            cx.theme().primary
                        } else {
                            cx.theme().muted_foreground
                        })),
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
        .child(toggle_switch(switch_id, enabled, false, move |next| {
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
