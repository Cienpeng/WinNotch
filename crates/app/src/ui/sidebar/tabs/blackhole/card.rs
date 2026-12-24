use std::sync::Arc;

use blackhole::{FileCategory, StashedFile};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, ClickEvent, FontWeight, Image, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, ObjectFit, ParentElement as _, Styled as _, StyledImage as _, Window, div, img,
    px,
};

pub(super) type CardClickFn = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
pub(super) type CardMouseDownFn = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;

/// Event callbacks wired by `BlackholeTabView` into each stashed file card.
pub(super) struct CardHandlers {
    pub(super) on_drag_press: CardMouseDownFn,
    pub(super) on_copy: CardClickFn,
    pub(super) on_reveal: CardClickFn,
    pub(super) on_remove: CardClickFn,
}

/// Renders a single File Blackhole card with thumbnail/icon, metadata, and quick actions.
pub(super) fn render_file_card(
    file: &StashedFile,
    thumbnail: Option<Arc<Image>>,
    is_copied: bool,
    handlers: CardHandlers,
    cx: &App,
) -> impl IntoElement + use<> {
    let card_id = ("bh-card", file.id.max(0) as usize);
    let remove_id = ("bh-remove", file.id.max(0) as usize);
    let copy_id = ("bh-copy", file.id.max(0) as usize);
    let reveal_id = ("bh-reveal", file.id.max(0) as usize);

    let category = file.category();
    let name = file.name.clone();
    let exists = file.exists;
    let subtitle = if exists {
        format!(
            "{} · {} · {}",
            category.label(),
            file.formatted_size(),
            file.formatted_added_time()
        )
    } else {
        "原文件已失效".to_owned()
    };

    let is_dark = cx.theme().is_dark();
    let bg = if is_dark {
        cx.theme().secondary
    } else {
        cx.theme().background
    };
    let hover_bg = if is_dark {
        cx.theme().secondary_hover
    } else {
        cx.theme().muted
    };
    let border = cx.theme().border.opacity(0.65);
    let radius = cx.theme().radius;
    let fg = cx.theme().foreground;
    let muted = cx.theme().muted_foreground;
    let danger = cx.theme().danger;
    let icon_bg = cx.theme().secondary;

    let preview = render_preview_box(
        category, thumbnail, exists, icon_bg, border, fg, muted, radius,
    );

    let info_col = v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(2.0))
        .child(
            div()
                .truncate()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(if exists { fg } else { muted })
                .child(name),
        )
        .child(if exists {
            h_flex().min_w_0().child(
                div()
                    .truncate()
                    .text_size(px(11.0))
                    .text_color(muted)
                    .child(subtitle),
            )
        } else {
            h_flex()
                .items_center()
                .gap_1()
                .child(
                    Icon::new(IconName::TriangleAlert)
                        .size(px(12.0))
                        .text_color(danger),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(11.0))
                        .text_color(danger)
                        .child(subtitle),
                )
        });

    let mut actions = h_flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

    if exists {
        let copy_btn = if is_copied {
            Button::new(copy_id)
                .success()
                .xsmall()
                .icon(IconName::Check)
                .label("已复制")
                .on_click(handlers.on_copy)
        } else {
            Button::new(copy_id)
                .ghost()
                .xsmall()
                .icon(IconName::Copy)
                .tooltip("复制文件")
                .on_click(handlers.on_copy)
        };
        let reveal_btn = Button::new(reveal_id)
            .ghost()
            .xsmall()
            .icon(IconName::FolderOpen)
            .tooltip("在资源管理器中定位")
            .on_click(handlers.on_reveal);
        actions = actions.child(copy_btn).child(reveal_btn);
    }

    let remove_tooltip = if exists {
        "移出黑洞"
    } else {
        "移出失效记录"
    };
    actions = actions.child(
        Button::new(remove_id)
            .ghost()
            .xsmall()
            .icon(IconName::Close)
            .tooltip(remove_tooltip)
            .on_click(handlers.on_remove),
    );

    let mut card = h_flex()
        .id(card_id)
        .w_full()
        .items_center()
        .gap_2p5()
        .px_2p5()
        .py_2()
        .rounded(radius)
        .border_1()
        .border_color(border)
        .bg(bg)
        .child(preview)
        .child(info_col)
        .child(actions);

    if exists {
        card = card
            .cursor_grab()
            .hover(move |s| s.bg(hover_bg))
            .on_mouse_down(MouseButton::Left, handlers.on_drag_press);
    } else {
        card = card.opacity(0.58);
    }

    card
}

#[allow(clippy::too_many_arguments)]
fn render_preview_box(
    category: FileCategory,
    thumbnail: Option<Arc<Image>>,
    exists: bool,
    bg: gpui_kit::Hsla,
    border: gpui_kit::Hsla,
    fg: gpui_kit::Hsla,
    muted: gpui_kit::Hsla,
    radius: gpui_kit::Pixels,
) -> impl IntoElement + use<> {
    let icon = category_icon(category);
    let icon_color = if exists { fg } else { muted };

    let mut box_el = div()
        .w(px(38.0))
        .h(px(38.0))
        .flex_shrink_0()
        .rounded(radius)
        .overflow_hidden()
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center();

    if exists && let Some(image) = thumbnail {
        box_el = box_el.child(
            img(image)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .with_fallback(move || {
                    Icon::new(icon.clone())
                        .size_4()
                        .text_color(icon_color)
                        .into_any_element()
                }),
        );
    } else {
        box_el = box_el.child(Icon::new(icon).size_4().text_color(icon_color));
    }

    box_el
}

fn category_icon(category: FileCategory) -> IconName {
    match category {
        FileCategory::Folder => IconName::Folder,
        FileCategory::Image => IconName::Frame,
        FileCategory::Document => IconName::FileText,
        FileCategory::Archive => IconName::Inbox,
        FileCategory::Code => IconName::SquareTerminal,
        FileCategory::Other => IconName::File,
    }
}
