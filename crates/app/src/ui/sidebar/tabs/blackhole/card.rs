use blackhole::StashedFile;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::{
    App, ClickEvent, Entity, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, ParentElement as _, Styled as _, Window, div, px, transparent_black,
};

use super::super::{ToolbarButtonTone, render_card_icon_button};
use super::ext_badge::render_ext_badge;
use super::{BLACKHOLE_TAG_EDIT_KEY_CONTEXT, CancelTagEdit};

pub(super) type CardClickFn = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
pub(super) type CardMouseDownFn = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;

/// Event callbacks wired by `BlackholeTabView` into each stashed file card.
pub(super) struct CardHandlers {
    pub(super) on_drag_press: CardMouseDownFn,
    pub(super) on_edit_tag: CardClickFn,
    pub(super) on_confirm_tag: CardClickFn,
    pub(super) on_cancel_tag: CardClickFn,
    pub(super) on_copy: CardClickFn,
    pub(super) on_reveal: CardClickFn,
    pub(super) on_remove: CardClickFn,
}

/// Renders a single File Blackhole card with adaptive suffix badge, optional inline tag editor,
/// and quick actions.
pub(super) fn render_file_card(
    file: &StashedFile,
    is_copied: bool,
    editing_tag_input: Option<&Entity<InputState>>,
    handlers: CardHandlers,
    cx: &App,
) -> impl IntoElement + use<> {
    let item_key = file.id.max(0) as usize;
    let card_id = ("bh-card", item_key);
    let tag_id = ("bh-tag", item_key);
    let confirm_id = ("bh-tag-ok", item_key);
    let cancel_id = ("bh-tag-cancel", item_key);
    let remove_id = ("bh-remove", item_key);
    let copy_id = ("bh-copy", item_key);
    let reveal_id = ("bh-reveal", item_key);

    let category = file.category();
    let title = file.display_name().to_owned();
    let has_tag = file.tag.is_some();
    let exists = file.exists;
    let is_editing = editing_tag_input.is_some();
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

    let badge = render_ext_badge(file.is_dir, &file.path, exists, cx);

    if let Some(tag_input) = editing_tag_input {
        let input_bg = cx.theme().input_background();
        let input_border = cx.theme().ring;
        let on_cancel_action = handlers.on_cancel_tag;
        let confirm_btn = render_card_icon_button(
            confirm_id,
            IconName::Check,
            true,
            ToolbarButtonTone::Success,
            "保存标签 (Enter)",
            handlers.on_confirm_tag,
            cx,
        );
        let cancel_btn = render_card_icon_button(
            cancel_id,
            IconName::Close,
            false,
            ToolbarButtonTone::Danger,
            "取消 (Esc)",
            Box::new(move |ev, window, cx| on_cancel_action(ev, window, cx)),
            cx,
        );

        let editor_row = h_flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_1p5()
            .key_context(BLACKHOLE_TAG_EDIT_KEY_CONTEXT)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(26.0))
                    .px_2()
                    .rounded(radius)
                    .bg(input_bg)
                    .border_1()
                    .border_color(input_border)
                    .flex()
                    .items_center()
                    .child(
                        Input::new(tag_input)
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .bg(transparent_black())
                            .border_0()
                            .shadow_none()
                            .rounded_none()
                            .px_0()
                            .py_0()
                            .h_auto()
                            .text_xs()
                            .line_height(px(16.0))
                            .text_color(fg),
                    ),
            )
            .child(confirm_btn)
            .child(cancel_btn);

        return h_flex()
            .id(card_id)
            .w_full()
            .items_center()
            .gap_2p5()
            .px_2p5()
            .py_2()
            .rounded(radius)
            .border_1()
            .border_color(input_border.opacity(0.65))
            .bg(bg)
            .child(badge)
            .child(editor_row);
    }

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
                .child(title),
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

    let tag_tooltip = if has_tag {
        "修改标签"
    } else {
        "设置标签"
    };
    actions = actions.child(render_card_icon_button(
        tag_id,
        gpui_kit::assets::IconName::Tag,
        has_tag,
        ToolbarButtonTone::Accent,
        tag_tooltip,
        handlers.on_edit_tag,
        cx,
    ));

    if exists {
        let copy_btn = if is_copied {
            render_card_icon_button(
                copy_id,
                IconName::Check,
                true,
                ToolbarButtonTone::Success,
                "已复制",
                handlers.on_copy,
                cx,
            )
        } else {
            render_card_icon_button(
                copy_id,
                IconName::Copy,
                false,
                ToolbarButtonTone::Accent,
                "复制文件",
                handlers.on_copy,
                cx,
            )
        };
        let reveal_btn = render_card_icon_button(
            reveal_id,
            IconName::FolderOpen,
            false,
            ToolbarButtonTone::Accent,
            "在资源管理器中定位",
            handlers.on_reveal,
            cx,
        );
        actions = actions.child(copy_btn).child(reveal_btn);
    }

    let remove_tooltip = if exists {
        "移出黑洞"
    } else {
        "移出失效记录"
    };
    actions = actions.child(render_card_icon_button(
        remove_id,
        IconName::Close,
        false,
        ToolbarButtonTone::Danger,
        remove_tooltip,
        handlers.on_remove,
        cx,
    ));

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
        .child(badge)
        .child(info_col)
        .child(actions);

    if exists && !is_editing {
        card = card
            .cursor_grab()
            .hover(move |s| s.bg(hover_bg))
            .on_mouse_down(MouseButton::Left, handlers.on_drag_press);
    } else if !exists {
        card = card.opacity(0.58);
    }

    let _ = CancelTagEdit;
    card
}
