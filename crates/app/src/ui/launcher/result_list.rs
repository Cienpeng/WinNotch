use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    ScrollEvent, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, px, rgba,
};
use launcher::{GroupCount, ResultKind, SearchResult, SearchTab};

use super::icon_cache::AppIconCache;
use super::icons::render_leading_badge;
use super::search::MAX_FILE_RESULTS;

pub(super) type RowClickFn = Box<dyn Fn(&usize, &mut Window, &mut App) + 'static>;
pub(super) type ScrollWheelFn = Box<dyn Fn(&ScrollEvent, &mut Window, &mut App) + 'static>;

/// Maps a logical selectable item index to the direct-child index inside the scrollable container,
/// accounting for non-selectable group heading rows shown in [`SearchTab::All`].
pub(super) fn logical_to_visual_index(
    active_tab: SearchTab,
    results: &[SearchResult],
    logical_idx: usize,
) -> usize {
    if results.is_empty() {
        return 0;
    }
    let clamped = logical_idx.min(results.len() - 1);
    if active_tab != SearchTab::All {
        return clamped;
    }
    let mut headings = 0_usize;
    for i in 0..=clamped {
        if i == 0 || results[i - 1].kind != results[i].kind {
            headings += 1;
        }
    }
    clamped + headings
}

/// Renders the scrollable result list with flat direct children and a bound `ScrollHandle`.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_result_list(
    active_tab: SearchTab,
    results: &[SearchResult],
    group_counts: &[GroupCount],
    selected_index: usize,
    user_selected_list: bool,
    has_calc_result: bool,
    everything_available: bool,
    file_total_count: usize,
    file_loading_more: bool,
    icon_cache: &mut AppIconCache,
    scroll_handle: &ScrollHandle,
    on_click_row: RowClickFn,
    on_scroll: ScrollWheelFn,
    cx: &App,
) -> impl IntoElement + use<> {
    if results.is_empty() {
        let (title, desc) = if active_tab == SearchTab::Files && !everything_available {
            (
                "未检测到 Everything 1.4 响应",
                "请确认 Everything 正在运行，且未以管理员身份启动（避免 UIPI 拦截 IPC 消息）。",
            )
        } else {
            (
                "没有匹配的结果",
                "试试更短的关键词，或按 Alt+←/→ 切换分类。",
            )
        };

        return v_flex()
            .flex_1()
            .min_h_0()
            .justify_center()
            .items_center()
            .gap_2()
            .px_6()
            .child(
                Icon::new(IconName::Search)
                    .size_6()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(cx.theme().foreground)
                    .child(title),
            )
            .child(
                div()
                    .text_xs()
                    .text_center()
                    .text_color(cx.theme().muted_foreground)
                    .child(desc),
            )
            .into_any_element();
    }

    let on_click = std::rc::Rc::new(on_click_row);
    let mut visual_rows: Vec<AnyElement> = Vec::with_capacity(results.len() + 5);

    for (idx, item) in results.iter().enumerate() {
        let show_heading =
            active_tab == SearchTab::All && (idx == 0 || results[idx - 1].kind != item.kind);
        if show_heading {
            let group = group_counts.iter().find(|g| g.kind == item.kind).copied();
            visual_rows.push(render_group_heading(
                item.kind,
                group,
                everything_available,
                cx,
            ));
        }

        let is_selected =
            idx == selected_index && (user_selected_list || (idx == 0 && !has_calc_result));
        let handler = on_click.clone();
        let row_id = SharedString::from(format!("launcher-row:{}", item.id));
        let leading = render_leading_badge(item, icon_cache, cx);
        let bg: Hsla = if is_selected {
            if cx.theme().is_dark() {
                cx.theme().primary.opacity(0.24)
            } else {
                rgba(0xDBEAFEFF).into()
            }
        } else {
            rgba(0x0000_0000).into()
        };
        let fg = if is_selected {
            // rgba(0x1E3A8AFF).into() // 深蓝文字
            cx.theme().accent_foreground
        } else {
            cx.theme().foreground
        };

        let row = h_flex()
            .id(row_id)
            .w_full()
            .flex_shrink_0()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded(cx.theme().radius)
            .bg(bg)
            .cursor_pointer()
            .hover(|s| {
                if is_selected {
                    s
                } else {
                    s.bg(cx.theme().secondary.opacity(0.55))
                }
            })
            .on_click(move |_, window, cx| handler(&idx, window, cx))
            .child(leading)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(fg)
                            .truncate()
                            .child(item.title.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(item.subtitle.clone()),
                    ),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(item.kind.label()),
                    )
                    .child(
                        div()
                            .w(px(36.0))
                            .flex()
                            .justify_end()
                            .child(if is_selected {
                                Kbd::label("↵").into_any_element()
                            } else {
                                div().into_any_element()
                            }),
                    ),
            );

        visual_rows.push(row.into_any_element());
    }

    if active_tab == SearchTab::Files {
        if file_loading_more {
            visual_rows.push(render_status_row("正在加载更多文件…", cx));
        } else if results.len() >= MAX_FILE_RESULTS && results.len() < file_total_count {
            let msg = format!(
                "已显示前 {} 条 / 共 {} 条，请输入更精确的关键词",
                results.len(),
                file_total_count
            );
            visual_rows.push(render_status_row(&msg, cx));
        } else if results.len() < file_total_count {
            let msg = format!(
                "已加载 {} / 共 {} 条，向下滚动加载更多",
                results.len(),
                file_total_count
            );
            visual_rows.push(render_status_row(&msg, cx));
        }
    }

    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(
            v_flex()
                .id("launcher-results")
                .size_full()
                .px_2()
                .py_1()
                .overflow_y_scroll()
                .track_scroll(scroll_handle)
                .on_scroll(move |event, window, cx| on_scroll(event, window, cx))
                .children(visual_rows),
        )
        .vertical_scrollbar(scroll_handle)
        .into_any_element()
}

fn render_group_heading(
    kind: ResultKind,
    group: Option<GroupCount>,
    everything_available: bool,
    cx: &App,
) -> AnyElement {
    let mut heading_text = kind.label().to_owned();
    if kind == ResultKind::File && !everything_available {
        heading_text.push_str("（Everything 未运行）");
    }
    let count_hint = group
        .filter(|g| g.is_truncated())
        .map(|g| format!("已显示 {} / 共 {} 条 · Alt+→", g.shown, g.total));

    h_flex()
        .w_full()
        .flex_shrink_0()
        .justify_between()
        .items_center()
        .px_3()
        .pt_2()
        .pb_1()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(div().font_weight(FontWeight::MEDIUM).child(heading_text))
        .when_some(count_hint, |el, hint| el.child(hint))
        .into_any_element()
}

fn render_status_row(label: &str, cx: &App) -> AnyElement {
    h_flex()
        .w_full()
        .flex_shrink_0()
        .justify_center()
        .items_center()
        .py_2()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(label.to_owned())
        .into_any_element()
}

/// Renders the bottom shortcut legend bar and optional transient toast pill.
pub(super) fn render_footer_bar(toast_message: Option<&str>, cx: &App) -> impl IntoElement + use<> {
    let hints = h_flex()
        .items_center()
        .gap_3()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(shortcut_hint("Enter", "打开"))
        .child(shortcut_hint("Ctrl+Enter", "定位"))
        .child(shortcut_hint("Ctrl+B", "吸入黑洞"));

    let toast = toast_message.map(|msg| {
        h_flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .px_2()
            .py_0p5()
            .rounded(cx.theme().radius)
            .bg(cx.theme().primary.opacity(0.16))
            .text_xs()
            .text_color(cx.theme().foreground)
            .child(Icon::new(IconName::Check).size_3())
            .child(msg.to_owned())
    });

    h_flex()
        .w_full()
        .flex_shrink_0()
        .justify_between()
        .items_center()
        .px_4()
        .py_2()
        .border_t_1()
        .border_color(cx.theme().border)
        .child(hints)
        .when_some(toast, |el, badge| el.child(badge))
}

fn shortcut_hint(key: &'static str, label: &'static str) -> impl IntoElement {
    h_flex()
        .items_center()
        .gap_1()
        .child(Kbd::label(key))
        .child(label)
}

#[cfg(test)]
#[path = "../../../../../tests/app/ui/launcher/result_list_tests.rs"]
mod tests;
