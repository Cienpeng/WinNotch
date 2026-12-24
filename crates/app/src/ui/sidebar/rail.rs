use core_state::FeatureToggles;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, v_flex};
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};

use super::tabs::SidebarTab;
use crate::theme::SIDEBAR_RAIL_WIDTH;

/// Renders the left vertical Activity Bar narrow rail (`文件黑洞 / 语义剪贴板` + bottom settings gear).
pub(super) fn render_rail(
    features: &FeatureToggles,
    active_tab: SidebarTab,
    ui_scale: f32,
    on_select_tab: impl Fn(SidebarTab, &mut Window, &mut App) + Clone + 'static,
    on_open_settings: impl Fn(&mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let mut top_icons = v_flex().w_full().items_center().gap_2();
    for tab in SidebarTab::ALL {
        if !tab.is_enabled(features) {
            continue;
        }
        let is_active = tab == active_tab;
        let cb = on_select_tab.clone();
        top_icons = top_icons.child(rail_tab_button(tab, is_active, cx, move |window, cx| {
            cb(tab, window, cx);
        }));
    }

    let settings_btn = div()
        .id("sidebar-rail-settings")
        .w(px(36.0))
        .h(px(36.0))
        .rounded(cx.theme().radius)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_color(cx.theme().muted_foreground)
        .hover(|s| {
            s.bg(cx.theme().background.opacity(0.65))
                .text_color(cx.theme().foreground)
        })
        .on_click(move |_, _, cx| on_open_settings(cx))
        .child(Icon::new(IconName::Settings).size(px(18.0)));

    v_flex()
        .w(px(SIDEBAR_RAIL_WIDTH * ui_scale.clamp(0.9, 1.15)))
        .h_full()
        .flex_shrink_0()
        .py_3()
        .justify_between()
        .items_center()
        .bg(cx.theme().secondary.opacity(0.45))
        .border_r_1()
        .border_color(cx.theme().border)
        .child(top_icons)
        .child(settings_btn)
}

fn rail_tab_button(
    tab: SidebarTab,
    active: bool,
    cx: &App,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (id, icon, tooltip_label) = match tab {
        SidebarTab::Blackhole => ("sidebar-rail-blackhole", IconName::Inbox, "文件黑洞"),
        SidebarTab::Clipboard => ("sidebar-rail-clipboard", IconName::Copy, "语义剪贴板"),
        SidebarTab::StickyNote => ("sidebar-rail-sticky-note", IconName::StickyNote, "贴一贴"),
        SidebarTab::FileLock => ("sidebar-rail-file-lock", IconName::FileLock, "锁死侦探"),
        SidebarTab::StickerBoard => ("sidebar-rail-sticker-board", IconName::Images, "贴图板"),
    };

    let mut wrapper = div()
        .relative()
        .w_full()
        .h(px(38.0))
        .flex()
        .items_center()
        .justify_center();

    if active {
        wrapper = wrapper.child(
            div()
                .absolute()
                .left(px(0.0))
                .top(px(9.0))
                .w(px(3.0))
                .h(px(20.0))
                .rounded_r_full()
                .bg(cx.theme().primary),
        );
    }

    let button = Button::new(id)
        .ghost()
        .icon(icon)
        .tooltip(tooltip_label)
        .on_click(move |_, window, cx| on_click(window, cx));

    wrapper.child(
        div()
            .w(px(36.0))
            .h(px(36.0))
            .rounded(cx.theme().radius)
            .flex()
            .items_center()
            .justify_center()
            .bg(if active {
                cx.theme().background.opacity(0.85)
            } else {
                cx.theme().secondary.opacity(0.0)
            })
            .text_color(if active {
                cx.theme().primary
            } else {
                cx.theme().muted_foreground
            })
            .child(button),
    )
}
