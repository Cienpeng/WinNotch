use clipboard::ContentKind;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::{
    App, ClickEvent, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, transparent_black,
};

use super::super::{ToolbarButtonTone, render_toolbar_icon_button};
use crate::theme::sticky_note_accent;

/// Active filter capsule selected in the semantic clipboard toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum ClipboardFilter {
    #[default]
    All,
    Pinned,
    Text,
    Code,
    Link,
    Color,
    Image,
}

impl ClipboardFilter {
    pub(super) const ALL: [Self; 7] = [
        Self::All,
        Self::Pinned,
        Self::Text,
        Self::Code,
        Self::Link,
        Self::Color,
        Self::Image,
    ];

    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Pinned => "置顶",
            Self::Text => "文本",
            Self::Code => "代码",
            Self::Link => "链接",
            Self::Color => "颜色",
            Self::Image => "图片",
        }
    }

    pub(super) const fn as_query_parts(self) -> (Option<ContentKind>, bool) {
        match self {
            Self::All => (None, false),
            Self::Pinned => (None, true),
            Self::Text => (Some(ContentKind::Text), false),
            Self::Code => (Some(ContentKind::Code), false),
            Self::Link => (Some(ContentKind::Link), false),
            Self::Color => (Some(ContentKind::Color), false),
            Self::Image => (Some(ContentKind::Image), false),
        }
    }
}

pub(super) type FilterClickFn = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
pub(super) type SelectFilterFn = Box<dyn Fn(&ClipboardFilter, &mut Window, &mut App) + 'static>;

/// Renders the clipboard search pill, evenly spaced filter tabs, and result summary.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_filter_bar(
    search_input: &Entity<InputState>,
    active_filter: ClipboardFilter,
    has_keyword: bool,
    total_shown: usize,
    unpinned_count: usize,
    on_select_filter: SelectFilterFn,
    on_clear_unpinned: FilterClickFn,
    cx: &App,
) -> impl IntoElement + use<> {
    let is_dark = cx.theme().is_dark();
    let accent = sticky_note_accent(is_dark);
    let surface_bg = if is_dark {
        cx.theme().secondary
    } else {
        cx.theme().background
    };
    let border_color = cx.theme().border.opacity(0.75);
    let fg = cx.theme().foreground.opacity(0.88);
    let muted = cx.theme().muted_foreground;
    let can_clear = unpinned_count > 0;

    let search_pill = h_flex()
        .flex_1()
        .min_w_0()
        .h(px(36.0))
        .items_center()
        .gap_2()
        .pl(px(12.0))
        .pr(px(10.0))
        .rounded_full()
        .bg(surface_bg)
        .border_1()
        .border_color(border_color)
        .child(
            Icon::new(IconName::Search)
                .size(px(13.5))
                .flex_shrink_0()
                .text_color(muted.opacity(0.72)),
        )
        .child(
            div().flex_1().min_w_0().child(
                Input::new(search_input)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .cleanable(true)
                    .bg(transparent_black())
                    .border_0()
                    .shadow_none()
                    .rounded_none()
                    .px_0()
                    .py_0()
                    .h_auto()
                    .text_size(px(13.0))
                    .line_height(px(18.0))
                    .text_color(fg),
            ),
        );

    let clear_btn = render_toolbar_icon_button(
        "cb-clear-unpinned",
        gpui_kit::assets::IconName::Trash,
        36.0,
        14.0,
        can_clear,
        false,
        ToolbarButtonTone::Danger,
        "清空所有未置顶的剪贴板记录",
        can_clear.then_some(on_clear_unpinned),
        cx,
    );

    let search_row = h_flex()
        .w_full()
        .flex_shrink_0()
        .items_center()
        .gap_2()
        .child(search_pill)
        .child(clear_btn);

    let on_select = std::rc::Rc::new(on_select_filter);
    let hover_bg = cx
        .theme()
        .secondary
        .opacity(if is_dark { 0.55 } else { 0.72 });
    let mut pills = h_flex().w_full().items_center().gap(px(2.0));
    for (idx, filter) in ClipboardFilter::ALL.into_iter().enumerate() {
        let selected = filter == active_filter;
        let cb = on_select.clone();
        let tab = div()
            .id(("cb-filter", idx))
            .flex_1()
            .min_w_0()
            .h(px(26.0))
            .rounded(px(7.0))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .whitespace_nowrap()
            .text_size(px(11.5))
            .font_weight(if selected {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .bg(if selected {
                accent.opacity(if is_dark { 0.20 } else { 0.12 })
            } else {
                transparent_black()
            })
            .text_color(if selected { accent } else { muted })
            .hover(move |s| {
                if selected {
                    s.bg(accent.opacity(if is_dark { 0.26 } else { 0.16 }))
                } else {
                    s.bg(hover_bg).text_color(fg)
                }
            })
            .on_click(move |_, window, cx| cb(&filter, window, cx))
            .child(filter.label());
        pills = pills.child(tab);
    }

    let summary_text = if has_keyword {
        format!("命中 {total_shown} 条")
    } else {
        format!("共 {total_shown} 条")
    };

    let summary_row = div()
        .w_full()
        .text_xs()
        .text_color(muted)
        .child(summary_text);

    v_flex()
        .w_full()
        .flex_shrink_0()
        .gap_2()
        .child(search_row)
        .child(pills)
        .child(summary_row)
}
