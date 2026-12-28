use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::{
    App, FontWeight, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, WindowControlArea, div,
    img, px, rgba,
};

use crate::assets::WINNOTCH_BRAND_ICON_PATH;

use super::SettingsPage;
use super::palette::{nav_bg, nav_divider};

/// Compact width of the left Fluent 2 navigation rail inside `settings_win`.
const NAV_WIDTH: f32 = 156.0;

/// Renders the Windows 11 Fluent 2 minimal left navigation sidebar for `settings_win`.
pub(super) fn render_sidebar_nav(
    active_page: SettingsPage,
    on_select: impl Fn(SettingsPage, &mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> impl IntoElement {
    let is_dark = cx.theme().is_dark();
    let rail_bg = nav_bg(is_dark);
    let selected_bg = if is_dark {
        rgba(0xFFFF_FF14)
    } else {
        rgba(0x0F17_2A0D)
    };
    let hover_bg = if is_dark {
        rgba(0xFFFF_FF0A)
    } else {
        rgba(0x0F17_2A08)
    };
    let unselected_fg = cx
        .theme()
        .foreground
        .opacity(if is_dark { 0.78 } else { 0.74 });
    let accent = cx.theme().primary;
    let version_text = format!("v{}", env!("CARGO_PKG_VERSION"));

    let brand_icon = if is_dark {
        div()
            .w(px(28.0))
            .h(px(28.0))
            .flex_shrink_0()
            .rounded(px(9.0))
            .bg(cx.theme().foreground.opacity(0.90))
            .flex()
            .items_center()
            .justify_center()
            .child(
                img(WINNOTCH_BRAND_ICON_PATH)
                    .w(px(24.0))
                    .h(px(24.0))
                    .object_fit(ObjectFit::Contain),
            )
            .into_any_element()
    } else {
        img(WINNOTCH_BRAND_ICON_PATH)
            .w(px(26.0))
            .h(px(26.0))
            .flex_shrink_0()
            .object_fit(ObjectFit::Contain)
            .into_any_element()
    };

    let brand_header = h_flex()
        .w_full()
        .pt(px(14.0))
        .pb(px(16.0))
        .px(px(12.0))
        .flex_shrink_0()
        .items_center()
        .gap(px(8.0))
        .window_control_area(WindowControlArea::Drag)
        .child(brand_icon)
        .child(
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child("WinNotch"),
        );

    let nav_items =
        v_flex()
            .w_full()
            .px(px(8.0))
            .gap(px(4.0))
            .children(SettingsPage::ALL.into_iter().map(|page| {
                let active = active_page == page;
                let select = on_select.clone();
                let mut item = div()
                    .id(("settings-nav", page as usize))
                    .relative()
                    .w_full()
                    .h(px(34.0))
                    .px(px(10.0))
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(13.0))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active {
                        cx.theme().foreground
                    } else {
                        unselected_fg
                    });

                if active {
                    item = item.bg(selected_bg).child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(9.0))
                            .w(px(3.0))
                            .h(px(16.0))
                            .rounded_full()
                            .bg(accent),
                    );
                } else {
                    item = item.hover(move |s| s.bg(hover_bg));
                }

                item.on_click(move |_, window, app_cx| select(page, window, app_cx))
                    .child(Icon::new(page.icon()).size(px(16.0)).text_color(if active {
                        accent
                    } else {
                        unselected_fg
                    }))
                    .child(page.label())
            }));

    let footer_version = div()
        .w_full()
        .px(px(14.0))
        .pb(px(12.0))
        .flex_shrink_0()
        .text_size(px(11.0))
        .text_color(cx.theme().muted_foreground.opacity(0.65))
        .child(version_text);

    v_flex()
        .w(px(NAV_WIDTH))
        .h_full()
        .flex_shrink_0()
        .bg(rail_bg)
        .border_r_1()
        .border_color(nav_divider(is_dark))
        .child(brand_header)
        .child(nav_items)
        .child(div().flex_1().window_control_area(WindowControlArea::Drag))
        .child(footer_version)
}
