use clipboard::{ClipboardItem, ContentKind};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::{
    App, FontWeight, Hsla, IntoElement, ObjectFit, ParentElement as _, Styled as _,
    StyledImage as _, div, img, px, rgba,
};

use crate::ui::image_cache::CachedImage;

/// Renders the semantic preview block for a clipboard entry (`Color` / `Code` / `Link` / `Image` / `Text`).
pub(super) fn render_semantic_body(
    item: &ClipboardItem,
    thumbnail: Option<CachedImage>,
    cx: &App,
) -> impl IntoElement + use<> {
    let surface_bg = cx.theme().background.opacity(0.68);
    let border = cx.theme().border;
    let fg = cx.theme().foreground;
    let muted = cx.theme().muted_foreground;
    let link_color = cx.theme().link;
    let mono_family = cx.theme().mono_font_family.clone();
    let radius = cx.theme().radius;

    match item.kind {
        ContentKind::Color => {
            render_color_body(item, border, fg, muted, mono_family, radius).into_any_element()
        }
        ContentKind::Code => {
            render_code_body(item, surface_bg, border, fg, mono_family, radius).into_any_element()
        }
        ContentKind::Link => render_link_body(item, link_color).into_any_element(),
        ContentKind::Image => {
            render_image_body(item, thumbnail, surface_bg, border, muted, fg, radius)
                .into_any_element()
        }
        ContentKind::Text => render_text_body(item, fg, muted).into_any_element(),
    }
}

pub(super) fn kind_icon(kind: ContentKind) -> IconName {
    match kind {
        ContentKind::Text => IconName::FileText,
        ContentKind::Code => IconName::SquareTerminal,
        ContentKind::Link => IconName::Globe,
        ContentKind::Color => IconName::Palette,
        ContentKind::Image => IconName::Frame,
    }
}

fn render_color_body(
    item: &ClipboardItem,
    border: Hsla,
    fg: Hsla,
    muted: Hsla,
    mono_family: gpui_kit::SharedString,
    radius: gpui_kit::Pixels,
) -> impl IntoElement + use<> {
    let [r, g, b, a] = item.color_rgba.unwrap_or([0, 0, 0, u8::MAX]);
    let hex_u32 = (u32::from(r) << 24) | (u32::from(g) << 16) | (u32::from(b) << 8) | u32::from(a);
    let raw_label = item.preview_text(1, 48);
    let rgba_label = item.color_rgba_label().unwrap_or_default();

    h_flex()
        .w_full()
        .items_center()
        .gap_2p5()
        .child(
            div()
                .w(px(34.0))
                .h(px(34.0))
                .flex_shrink_0()
                .rounded(radius)
                .border_1()
                .border_color(border)
                .bg(rgba(hex_u32)),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.0))
                .child(
                    div()
                        .truncate()
                        .font_family(mono_family)
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .child(raw_label),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(11.0))
                        .text_color(muted)
                        .child(rgba_label),
                ),
        )
}

fn render_code_body(
    item: &ClipboardItem,
    surface_bg: Hsla,
    border: Hsla,
    fg: Hsla,
    mono_family: gpui_kit::SharedString,
    radius: gpui_kit::Pixels,
) -> impl IntoElement + use<> {
    let snippet = item.preview_text(4, 56);
    div()
        .w_full()
        .px_2()
        .py_1p5()
        .rounded(radius)
        .bg(surface_bg)
        .border_1()
        .border_color(border)
        .overflow_hidden()
        .font_family(mono_family)
        .text_size(px(11.0))
        .line_height(px(15.0))
        .text_color(fg)
        .child(snippet)
}

fn render_link_body(item: &ClipboardItem, link_color: Hsla) -> impl IntoElement + use<> {
    let url = item.preview_text(2, 64);
    h_flex()
        .w_full()
        .items_start()
        .gap_2()
        .child(
            div()
                .pt(px(2.0))
                .flex_shrink_0()
                .child(Icon::new(IconName::Globe).size_3p5().text_color(link_color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .line_height(px(16.0))
                .text_color(link_color)
                .child(url),
        )
}

fn render_image_body(
    item: &ClipboardItem,
    thumbnail: Option<CachedImage>,
    surface_bg: Hsla,
    border: Hsla,
    muted: Hsla,
    fg: Hsla,
    radius: gpui_kit::Pixels,
) -> impl IntoElement + use<> {
    let resolution = item.resolution_label();
    let mut frame = div()
        .relative()
        .w_full()
        .h(px(92.0))
        .rounded(radius)
        .overflow_hidden()
        .bg(surface_bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center();

    if let Some(image) = thumbnail {
        frame = frame.child(
            img(image.to_source())
                .size_full()
                .object_fit(ObjectFit::Contain)
                .with_fallback(move || {
                    Icon::new(IconName::Frame)
                        .size_5()
                        .text_color(muted)
                        .into_any_element()
                }),
        );
    } else {
        frame = frame.child(Icon::new(IconName::Frame).size_5().text_color(muted));
    }

    if let Some(badge) = resolution {
        frame = frame.child(
            div()
                .absolute()
                .right_1p5()
                .bottom_1p5()
                .px_1p5()
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(rgba(0x0000_00B8))
                .text_size(px(10.0))
                .text_color(fg)
                .child(badge),
        );
    }
    frame
}

fn render_text_body(item: &ClipboardItem, fg: Hsla, muted: Hsla) -> impl IntoElement + use<> {
    let preview = item.preview_text(3, 64);
    let chars = item.char_count();
    v_flex()
        .w_full()
        .gap_1()
        .child(
            div()
                .w_full()
                .text_xs()
                .line_height(px(16.0))
                .text_color(fg)
                .child(preview),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(muted)
                .child(format!("{chars} 字")),
        )
}
