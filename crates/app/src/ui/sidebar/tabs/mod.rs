mod blackhole;
mod clipboard;
mod file_lock;
mod sticker_board;
mod sticky_note;

use core_state::SidebarTab;
use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, v_flex};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, div, px, transparent_black,
};

use crate::ui::common::ClickCallback;

pub(super) use blackhole::{BlackholeTabView, init_keybindings as init_blackhole_keys};
pub(super) use clipboard::ClipboardTabView;
pub(super) use file_lock::FileLockTabView;
pub(super) use sticker_board::{StickerBoardTabView, init_keybindings as init_sticker_board_keys};
pub(super) use sticky_note::StickyNoteTabView;

/// Dispatches active tab content for `SidebarView` using lazily initialized tab entities.
pub(super) fn render_tab(
    tab: SidebarTab,
    blackhole_tab: Option<&Entity<BlackholeTabView>>,
    clipboard_tab: Option<&Entity<ClipboardTabView>>,
    sticky_note_tab: Option<&Entity<StickyNoteTabView>>,
    file_lock_tab: Option<&Entity<FileLockTabView>>,
    sticker_board_tab: Option<&Entity<StickerBoardTabView>>,
) -> AnyElement {
    match tab {
        SidebarTab::Blackhole => blackhole_tab
            .map(|e| e.clone().into_any_element())
            .unwrap_or_else(|| div().into_any_element()),
        SidebarTab::Clipboard => clipboard_tab
            .map(|e| e.clone().into_any_element())
            .unwrap_or_else(|| div().into_any_element()),
        SidebarTab::StickyNote => sticky_note_tab
            .map(|e| e.clone().into_any_element())
            .unwrap_or_else(|| div().into_any_element()),
        SidebarTab::FileLock => file_lock_tab
            .map(|e| e.clone().into_any_element())
            .unwrap_or_else(|| div().into_any_element()),
        SidebarTab::StickerBoard => sticker_board_tab
            .map(|e| e.clone().into_any_element())
            .unwrap_or_else(|| div().into_any_element()),
    }
}

/// Minimal centered empty-state placeholder rendered on an opaque card surface (no blur bleed).
pub(super) fn render_empty_placeholder(
    icon: impl Into<IconName>,
    title: &str,
    cx: &App,
) -> gpui_kit::Div {
    let icon = icon.into();
    let is_dark = cx.theme().is_dark();
    let panel_bg = if is_dark {
        cx.theme().secondary
    } else {
        cx.theme().background
    };
    v_flex()
        .size_full()
        .rounded(px(12.0))
        .border_1()
        .border_color(cx.theme().border.opacity(0.75))
        .bg(panel_bg)
        .justify_center()
        .items_center()
        .gap_2p5()
        .px_4()
        .py_6()
        .child(
            div()
                .w(px(40.0))
                .h(px(40.0))
                .rounded(cx.theme().radius_lg)
                .bg(cx.theme().secondary)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(icon)
                        .size_5()
                        .text_color(cx.theme().muted_foreground),
                ),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().muted_foreground)
                .child(title.to_owned()),
        )
}

/// Dashed rounded empty-state drop zone shared by drag-and-drop sidebar tabs.
pub(super) fn render_dashed_drop_placeholder(
    icon: impl Into<IconName>,
    title: &str,
    cx: &App,
) -> gpui_kit::Div {
    let is_dark = cx.theme().is_dark();
    let card_bg = if is_dark {
        cx.theme().secondary.opacity(0.72)
    } else {
        cx.theme().background
    };
    let border = cx.theme().border.opacity(0.85);
    let muted = cx.theme().muted_foreground;

    v_flex()
        .w_full()
        .flex_1()
        .min_h(px(160.0))
        .rounded(px(12.0))
        .border_1()
        .border_dashed()
        .border_color(border)
        .bg(card_bg)
        .items_center()
        .justify_center()
        .gap_2p5()
        .child(
            div()
                .w(px(40.0))
                .h(px(40.0))
                .rounded(cx.theme().radius_lg)
                .bg(cx
                    .theme()
                    .secondary
                    .opacity(if is_dark { 0.8 } else { 0.7 }))
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(icon.into()).size_5().text_color(muted)),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(muted)
                .child(title.to_owned()),
        )
}

/// Semantic hover/active color tone for circular sidebar toolbar icon buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToolbarButtonTone {
    Accent,
    Success,
    Danger,
}

fn tone_color(tone: ToolbarButtonTone, is_dark: bool, cx: &App) -> Hsla {
    match tone {
        ToolbarButtonTone::Accent => crate::theme::sticky_note_accent(is_dark),
        ToolbarButtonTone::Success => cx.theme().success,
        ToolbarButtonTone::Danger => cx.theme().danger,
    }
}

/// Compact circular icon button for sidebar card rows with semantic hover/active styling
/// matching `render_toolbar_icon_button`.
pub(super) fn render_card_icon_button(
    id: impl Into<ElementId>,
    icon: impl Into<IconName>,
    active_tint: bool,
    tone: ToolbarButtonTone,
    tooltip_text: &'static str,
    on_click: ClickCallback,
    cx: &App,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let is_dark = cx.theme().is_dark();
    let muted = cx.theme().muted_foreground;
    let color = tone_color(tone, is_dark, cx);

    let (bg, border, fg) = if active_tint {
        (
            color.opacity(if is_dark { 0.18 } else { 0.11 }),
            color.opacity(if is_dark { 0.38 } else { 0.28 }),
            color,
        )
    } else {
        (
            transparent_black(),
            transparent_black(),
            muted.opacity(if is_dark { 0.68 } else { 0.62 }),
        )
    };

    let hover_bg = color.opacity(if active_tint {
        if is_dark { 0.28 } else { 0.18 }
    } else if is_dark {
        0.22
    } else {
        0.12
    });
    let hover_border = color.opacity(if is_dark { 0.45 } else { 0.35 });
    let active_bg = color.opacity(if is_dark { 0.32 } else { 0.22 });
    let active_border = color.opacity(0.50);

    div()
        .id(id.into())
        .w(px(24.0))
        .h(px(24.0))
        .flex_shrink_0()
        .rounded_full()
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .hover(move |s| s.bg(hover_bg).border_color(hover_border).text_color(color))
        .active(move |s| {
            s.bg(active_bg)
                .border_color(active_border)
                .text_color(color)
        })
        .tooltip(move |window, cx| Tooltip::new(tooltip_text).build(window, cx))
        .on_click(on_click)
        .child(Icon::new(icon.into()).size(px(13.0)))
}

/// Standalone circular icon button with consistent surface, border, hover, and active feedback.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_toolbar_icon_button(
    id: impl Into<ElementId>,
    icon: impl Into<IconName>,
    size_px: f32,
    icon_size_px: f32,
    enabled: bool,
    active_tint: bool,
    tone: ToolbarButtonTone,
    tooltip_text: &'static str,
    on_click: Option<ClickCallback>,
    cx: &App,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let is_dark = cx.theme().is_dark();
    let surface_bg = if is_dark {
        cx.theme().secondary
    } else {
        cx.theme().background
    };
    let border_color = cx.theme().border.opacity(0.75);
    let muted = cx.theme().muted_foreground;
    let tone_color = tone_color(tone, is_dark, cx);

    let (bg, border, fg) = if active_tint {
        (
            tone_color.opacity(if is_dark { 0.22 } else { 0.14 }),
            tone_color.opacity(if is_dark { 0.45 } else { 0.35 }),
            tone_color,
        )
    } else if enabled {
        (surface_bg, border_color, muted.opacity(0.80))
    } else {
        (
            surface_bg.opacity(if is_dark { 0.55 } else { 0.65 }),
            border_color.opacity(0.55),
            muted.opacity(0.32),
        )
    };

    let mut btn = div()
        .id(id.into())
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center()
        .text_color(fg)
        .child(Icon::new(icon.into()).size(px(icon_size_px)));

    if enabled && let Some(handler) = on_click {
        btn = btn
            .cursor_pointer()
            .hover(move |s| {
                s.bg(tone_color.opacity(if is_dark { 0.22 } else { 0.12 }))
                    .border_color(tone_color.opacity(if is_dark { 0.45 } else { 0.35 }))
                    .text_color(tone_color)
            })
            .active(move |s| {
                s.bg(tone_color.opacity(if is_dark { 0.30 } else { 0.20 }))
                    .border_color(tone_color.opacity(0.50))
                    .text_color(tone_color)
            })
            .tooltip(move |window, cx| Tooltip::new(tooltip_text).build(window, cx))
            .on_click(handler);
    } else if active_tint {
        btn = btn.tooltip(move |window, cx| Tooltip::new(tooltip_text).build(window, cx));
    }

    btn
}

/// Opaque rounded panel framing scrollable card lists so Acrylic blur stays on the outer shell.
pub(super) fn solid_list_panel(cx: &App) -> gpui_kit::Div {
    let is_dark = cx.theme().is_dark();
    let panel_bg = if is_dark {
        cx.theme().background
    } else {
        cx.theme().secondary
    };
    v_flex()
        .w_full()
        .flex_1()
        .min_h_0()
        .p_2()
        .rounded(px(12.0))
        .border_1()
        .border_color(cx.theme().border.opacity(0.65))
        .bg(panel_bg)
        .overflow_hidden()
}
