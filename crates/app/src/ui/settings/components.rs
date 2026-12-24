use std::path::Path;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::{
    AnyElement, App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, WindowControlArea, div, px,
};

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

/// Elevated light card container used across Settings Center sections (no internal dividers).
pub(super) fn section_card(cx: &App) -> gpui_kit::Div {
    v_flex()
        .w_full()
        .rounded(cx.theme().radius_lg)
        .bg(cx.theme().background)
        .border_1()
        .border_color(cx.theme().border)
        .px_4()
        .py_3()
        .gap_3()
        .overflow_hidden()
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

/// Inline segmented selector built with `Button` (`primary` for active, `ghost` for inactive).
pub(super) fn segmented_options<T: Copy + PartialEq + 'static>(
    prefix: &'static str,
    items: &[T],
    active: T,
    label_of: impl Fn(T) -> &'static str,
    on_select: impl Fn(T) + Clone + 'static,
    cx: &App,
) -> impl IntoElement {
    h_flex()
        .p(px(3.0))
        .gap(px(2.0))
        .rounded(cx.theme().radius + px(2.0))
        .bg(cx.theme().secondary)
        .border_1()
        .border_color(cx.theme().border)
        .children(items.iter().copied().enumerate().map(|(idx, item)| {
            let is_active = item == active;
            let cb = on_select.clone();
            let mut btn = Button::new((prefix, idx)).xsmall().label(label_of(item));
            btn = if is_active {
                btn.primary()
            } else {
                btn.ghost()
            };
            btn.on_click(move |_, _, _| cb(item))
        }))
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

/// Minimal single-line page heading placed at the top of each settings route.
pub(super) fn page_header(title: &'static str, cx: &App) -> impl IntoElement {
    div()
        .w_full()
        .text_base()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().foreground)
        .child(title)
}

/// Formats a byte count into a human-readable size string (`B` / `KB` / `MB`).
pub(super) fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Recursively sums regular file sizes under `path` (0 when missing or unreadable).
pub(super) fn path_size_bytes(path: &Path) -> u64 {
    let Ok(meta) = std::fs::metadata(path) else {
        return 0;
    };
    if meta.is_file() {
        return meta.len();
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| path_size_bytes(&entry.path()))
        .sum()
}
