use gpui_kit::{
    App, DragMoveEvent, ExternalPaths, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Styled as _, Window, div, px, svg,
};

use crate::theme::{
    PET_NOTCH_SIZE, notch_accent_playing, notch_drop_border_active, notch_drop_fill_active,
    notch_drop_slot_bg, notch_drop_slot_border, notch_pet_accent, notch_pin_warning,
    notch_text_primary, notch_text_secondary,
};
use crate::ui::pet_canvas::render_pet_canvas;

use super::drop_hub::{DropTarget, DropToast};
use super::drop_hub_actions::DropHubSlotHandlers;
use super::idle_view::PetSlotProps;

/// Boxed slot drag-move listener bound independently to each drop-hub capsule.
pub(super) type SlotDragMoveHandler =
    Box<dyn Fn(&DragMoveEvent<ExternalPaths>, &mut Window, &mut App) + 'static>;

/// Boxed slot drop listener bound independently to each drop-hub capsule.
pub(super) type SlotDropHandler = Box<dyn Fn(&ExternalPaths, &mut Window, &mut App) + 'static>;

/// Renders the expanded top-notch drop hub with optional pet row and equal-width capsule slots.
pub(super) fn render_drop_hub(
    targets: &[DropTarget],
    hovered_target: Option<DropTarget>,
    pet: PetSlotProps<'_>,
    ui_scale: f32,
    mut handlers: DropHubSlotHandlers,
) -> impl IntoElement {
    let mut slots_row = div()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0 * ui_scale));

    for &target in targets {
        let is_hovered = hovered_target == Some(target);
        slots_row = slots_row.child(render_slot_capsule(
            target,
            is_hovered,
            ui_scale,
            handlers.take_move(target),
            handlers.take_drop(target),
        ));
    }

    let mut container = div()
        .size_full()
        .px(px(12.0 * ui_scale))
        .pt(px(if pet.enabled { 6.0 } else { 10.0 } * ui_scale))
        .pb(px(12.0 * ui_scale))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.0 * ui_scale));

    if pet.enabled {
        container = container.child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(render_pet_canvas(
                    pet.skin_id,
                    pet.state.pose(),
                    pet.state.frame(),
                    (PET_NOTCH_SIZE + 4.0) * ui_scale,
                )),
        );
    }

    container.child(slots_row)
}

fn render_slot_capsule(
    target: DropTarget,
    is_hovered: bool,
    ui_scale: f32,
    on_drag_move: SlotDragMoveHandler,
    on_drop: SlotDropHandler,
) -> impl IntoElement {
    let bg = if is_hovered {
        notch_drop_fill_active()
    } else {
        notch_drop_slot_bg()
    };
    let border = if is_hovered {
        notch_drop_border_active()
    } else {
        notch_drop_slot_border()
    };
    let icon_color = if is_hovered {
        notch_pet_accent()
    } else {
        notch_text_secondary()
    };

    div()
        .id(target.element_id())
        .flex_1()
        .min_w_0()
        .h(px(46.0 * ui_scale))
        .px(px(10.0 * ui_scale))
        .rounded(px(12.0 * ui_scale))
        .border_1()
        .border_color(border)
        .bg(bg)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0 * ui_scale))
        .drag_over::<ExternalPaths>(|style, _, _, _| {
            style
                .bg(notch_drop_fill_active())
                .border_color(notch_drop_border_active())
        })
        .on_drag_move::<ExternalPaths>(on_drag_move)
        .on_drop::<ExternalPaths>(on_drop)
        .child(
            svg()
                .path(target.icon().path())
                .size(px(15.0 * ui_scale))
                .flex_shrink_0()
                .text_color(icon_color),
        )
        .child(
            div()
                .text_size(px(12.5 * ui_scale))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(notch_text_primary())
                .whitespace_nowrap()
                .child(target.label()),
        )
}

/// Renders the brief `1.2s` post-drop confirmation or warning capsule inside the notch.
pub(super) fn render_drop_toast(toast: &DropToast, ui_scale: f32) -> impl IntoElement {
    let icon_color = if toast.is_warning {
        notch_pin_warning()
    } else {
        notch_accent_playing()
    };

    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(7.0 * ui_scale))
        .px(px(12.0 * ui_scale))
        .pt(px(2.0 * ui_scale))
        .pb(px(3.0 * ui_scale))
        .child(
            svg()
                .path(toast.icon.path())
                .size(px(14.5 * ui_scale))
                .flex_shrink_0()
                .text_color(icon_color),
        )
        .child(
            div()
                .text_size(px(12.5 * ui_scale))
                .font_weight(FontWeight::MEDIUM)
                .text_color(notch_text_primary())
                .whitespace_nowrap()
                .child(toast.message.clone()),
        )
}
