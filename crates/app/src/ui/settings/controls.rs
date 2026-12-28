use gpui_kit::base::{
    Checkbox as BaseCheckbox, CheckboxIndicator, CheckboxState, NumberInput as BaseNumberInput,
    StepAction,
};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::Select;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex,
};
use gpui_kit::{
    App, ElementId, Entity, Focusable as _, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, TextAlign, Window, div, px,
    rgba, transparent_black,
};

use super::ModeSelectState;
use super::palette::{danger_colors, icon_charcoal, nav_divider, soft_button_fills};

/// Boxed click handler for settings icon actions.
pub(super) type IconActionFn = Box<dyn Fn(&mut Window, &mut App) + 'static>;

/// Borderless `28×28` rounded-6 ghost trash icon button with soft red hover feedback.
///
/// When `enabled` is `false`, renders at very low opacity without hover or click interactivity.
pub(super) fn ghost_trash_button(
    id: impl Into<ElementId>,
    enabled: bool,
    tooltip_text: Option<&'static str>,
    on_click: Option<IconActionFn>,
    cx: &App,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let is_dark = cx.theme().is_dark();
    let (hover_bg, active_bg, danger_fg) = danger_colors(is_dark);
    let rest_fg = if enabled {
        rgba(0xA1A1_AAFF)
    } else if is_dark {
        rgba(0xA1A1_AA33)
    } else {
        rgba(0xA1A1_AA3D)
    };

    let mut btn = div()
        .id(id.into())
        .w(px(28.0))
        .h(px(28.0))
        .flex_shrink_0()
        .rounded(px(9.0))
        .flex()
        .items_center()
        .justify_center()
        .text_color(rest_fg)
        .child(Icon::new(gpui_kit::assets::IconName::Trash).size(px(14.0)));

    if enabled && let Some(handler) = on_click {
        btn = btn
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg).text_color(danger_fg))
            .active(move |s| s.bg(active_bg).text_color(danger_fg))
            .on_click(move |_, window, cx| handler(window, cx));
        if let Some(tip) = tooltip_text {
            btn = btn.tooltip(move |window, cx| Tooltip::new(tip).build(window, cx));
        }
    }

    btn
}

/// Soft borderless `28px` secondary button for page headers and subtle auxiliary actions.
pub(super) fn soft_action_button(
    id: impl Into<ElementId>,
    icon: impl Into<Icon>,
    label: &'static str,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let is_dark = cx.theme().is_dark();
    let (bg, hover_bg, active_bg) = soft_button_fills(is_dark);
    let fg = icon_charcoal(is_dark);

    h_flex()
        .id(id.into())
        .h(px(28.0))
        .px(px(10.0))
        .rounded(px(9.0))
        .bg(bg)
        .cursor_pointer()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .hover(move |s| s.bg(hover_bg))
        .active(move |s| s.bg(active_bg))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(Icon::new(icon).size(px(13.0)).text_color(fg))
        .child(label)
}

/// Compact semantic toggle switch wrapping `gpui_kit::component::switch::Switch`.
pub(super) fn toggle_switch(
    id: impl Into<ElementId>,
    checked: bool,
    disabled: bool,
    cx: &App,
    on_toggle: impl Fn(bool) + 'static,
) -> impl IntoElement {
    Switch::new(id)
        .small()
        .checked(checked)
        .disabled(disabled)
        .color(cx.theme().primary)
        .on_change(move |next, _, _| on_toggle(*next))
}

/// Crisp `16×16` rounded-5 checkbox using the theme primary accent and native `gpui_kit::base::Checkbox`.
pub(super) fn calm_checkbox(
    id: impl Into<ElementId>,
    checked: bool,
    disabled: bool,
    accessibility_label: &'static str,
    cx: &App,
    on_toggle: impl Fn(bool) + 'static,
) -> impl IntoElement {
    let is_dark = cx.theme().is_dark();
    let accent = cx.theme().primary;
    let accent_hover = cx.theme().primary_hover;
    let check_fg = cx.theme().primary_foreground;
    let unchecked_border = if is_dark {
        rgba(0xFFFF_FF3D)
    } else {
        rgba(0x0F17_2A38)
    };
    let state = if checked {
        CheckboxState::Checked
    } else {
        CheckboxState::Unchecked
    };

    let mut indicator = CheckboxIndicator::new()
        .state(state)
        .disabled(disabled)
        .size_full()
        .flex()
        .items_center()
        .justify_center();

    if checked {
        indicator = indicator.child(
            Icon::new(IconName::Check)
                .size(px(11.0))
                .text_color(check_fg),
        );
    }

    let mut checkbox = BaseCheckbox::new(id)
        .state(state)
        .disabled(disabled)
        .accessibility_label(accessibility_label)
        .w(px(16.0))
        .h(px(16.0))
        .flex_shrink_0()
        .rounded(px(5.5))
        .border_1()
        .bg(if checked { accent } else { transparent_black() })
        .border_color(if checked {
            accent
        } else {
            unchecked_border.into()
        })
        .flex()
        .items_center()
        .justify_center()
        .on_change(move |next, _, window, _| {
            window.prevent_default();
            on_toggle(next == CheckboxState::Checked);
        })
        .child(indicator);

    if !disabled {
        checkbox = checkbox.cursor_pointer().hover(move |s| {
            if checked {
                s.bg(accent_hover).border_color(accent_hover)
            } else {
                s.border_color(accent.opacity(0.75))
                    .bg(accent.opacity(0.06))
            }
        });
    }

    checkbox
}

/// Borderless soft-filled numeric spinbox with keyboard editing and right-aligned Up/Down arrows.
pub(super) fn scale_spinbox(
    state: &Entity<InputState>,
    on_step: impl Fn(StepAction, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let is_dark = cx.theme().is_dark();
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let (rest_bg, hover_bg, active_bg) = soft_button_fills(is_dark);
    let bg = if focused { hover_bg } else { rest_bg };
    let divider_color = nav_divider(is_dark);
    let btn_fg = icon_charcoal(is_dark);
    let btn_disabled_fg = cx.theme().muted_foreground.opacity(0.45);
    let inner_radius = px(9.0);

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
                .hover(move |s| s.bg(hover_bg))
                .active(move |s| s.bg(active_bg))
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
                .hover(move |s| s.bg(hover_bg))
                .active(move |s| s.bg(active_bg))
                .styles(|styles| styles.disabled(|s| s.text_color(btn_disabled_fg)))
                .child(Icon::new(IconName::ChevronDown).size(px(11.0)))
        });

    div()
        .w(px(96.0))
        .h(px(28.0))
        .flex_shrink_0()
        .rounded(px(9.0))
        .overflow_hidden()
        .bg(bg)
        .child(content)
}

/// Borderless soft-filled click-to-select dropdown built on `gpui_kit::component::select::Select`.
pub(super) fn mode_select<T: Copy + PartialEq + 'static>(
    id: &'static str,
    accessibility_label: &'static str,
    state: &Entity<ModeSelectState<T>>,
    cx: &App,
) -> impl IntoElement {
    let (rest_bg, hover_bg, _) = soft_button_fills(cx.theme().is_dark());
    div()
        .w(px(136.0))
        .h(px(28.0))
        .flex_shrink_0()
        .rounded(px(9.0))
        .bg(rest_bg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(
            Select::new(state)
                .id(id)
                .small()
                .appearance(false)
                .border_0()
                .size_full()
                .text_color(cx.theme().foreground)
                .accessibility_label(accessibility_label),
        )
}
