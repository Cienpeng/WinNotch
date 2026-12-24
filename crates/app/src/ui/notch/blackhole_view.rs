use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::{
    AsyncApp, Context, FontWeight, IntoElement, ParentElement as _, Styled as _, Task, div, px, svg,
};

use crate::theme::{
    PET_NOTCH_SIZE, notch_accent_playing, notch_drop_border, notch_drop_border_active,
    notch_drop_fill, notch_drop_fill_active, notch_pet_accent, notch_text_muted,
    notch_text_primary, notch_text_secondary,
};
use crate::ui::pet_canvas::render_pet_canvas;

use super::NotchView;
use super::idle_view::PetSlotProps;

/// Display duration for the brief post-drop ingest confirmation capsule.
pub(super) const BLACKHOLE_FEEDBACK_DURATION: Duration = Duration::from_millis(1200);

/// Local `NotchView` state tracking Blackhole stash count, OLE hover state, and feedback timer.
pub(super) struct BlackholeNotchState {
    stashed_count: usize,
    drag_active: bool,
    feedback_ingested: Option<usize>,
    _feedback_task: Option<Task<()>>,
}

impl BlackholeNotchState {
    pub(super) fn new(stashed_count: usize, drag_active: bool) -> Self {
        Self {
            stashed_count,
            drag_active,
            feedback_ingested: None,
            _feedback_task: None,
        }
    }

    pub(super) fn stashed_count(&self) -> usize {
        self.stashed_count
    }

    pub(super) fn drag_active(&self) -> bool {
        self.drag_active
    }

    pub(super) fn feedback_count(&self) -> Option<usize> {
        self.feedback_ingested
    }

    pub(super) fn set_count(&mut self, count: usize) {
        self.stashed_count = count;
    }

    pub(super) fn set_drag_active(&mut self, active: bool) {
        self.drag_active = active;
    }

    pub(super) fn show_ingest_feedback(
        &mut self,
        ingested_count: usize,
        total_count: usize,
        cx: &mut Context<NotchView>,
    ) {
        self.stashed_count = total_count;
        self.drag_active = false;
        self.feedback_ingested = Some(ingested_count);
        self._feedback_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            cx.background_executor()
                .timer(BLACKHOLE_FEEDBACK_DURATION)
                .await;
            let _ = this.update(cx, |view, cx| {
                view.clear_blackhole_feedback();
                cx.notify();
            });
        }));
    }

    pub(super) fn clear_feedback(&mut self) {
        self.feedback_ingested = None;
        self._feedback_task = None;
    }
}

/// Renders the expanded `BlackholeDrop` dashed receptacle (`360 × 110 * ui_scale`).
pub(super) fn render_drop_zone(
    stashed_count: usize,
    drag_over: bool,
    pet: PetSlotProps<'_>,
    ui_scale: f32,
) -> impl IntoElement {
    let border_color = if drag_over {
        notch_drop_border_active()
    } else {
        notch_drop_border()
    };
    let fill_color = if drag_over {
        notch_drop_fill_active()
    } else {
        notch_drop_fill()
    };
    let icon_color = if drag_over {
        notch_pet_accent()
    } else {
        notch_text_primary()
    };
    let hint = if stashed_count == 0 {
        "当前已暂存 0 个文件 · 零拷贝索引".to_owned()
    } else {
        format!("当前已暂存 {stashed_count} 个文件")
    };

    div()
        .size_full()
        .px(px(12.0 * ui_scale))
        .pt(px(8.0 * ui_scale))
        .pb(px(12.0 * ui_scale))
        .child(
            div()
                .size_full()
                .rounded(px(14.0 * ui_scale))
                .border_1()
                .border_dashed()
                .border_color(border_color)
                .bg(fill_color)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.0 * ui_scale))
                .child(if pet.enabled {
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(render_pet_canvas(
                            pet.skin_id,
                            pet.state.pose(),
                            pet.state.frame(),
                            (PET_NOTCH_SIZE + 8.0) * ui_scale,
                        ))
                } else {
                    div()
                        .w(px(30.0 * ui_scale))
                        .h(px(30.0 * ui_scale))
                        .rounded(px(9.0 * ui_scale))
                        .bg(if drag_over {
                            notch_drop_fill_active()
                        } else {
                            notch_drop_fill()
                        })
                        .border_1()
                        .border_color(border_color)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            svg()
                                .path(IconName::Inbox.path())
                                .size(px(16.0 * ui_scale))
                                .text_color(icon_color),
                        )
                })
                .child(
                    div()
                        .text_size(px(13.5 * ui_scale))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(notch_text_primary())
                        .child("松手暂存到文件黑洞"),
                )
                .child(
                    div()
                        .text_size(px(11.0 * ui_scale))
                        .text_color(notch_text_secondary())
                        .child(hint),
                ),
        )
}

/// Renders the brief `1.2s` post-drop capsule confirmation (`已吸入 N 个文件`).
pub(super) fn render_ingest_feedback(
    ingested_count: usize,
    total_count: usize,
    ui_scale: f32,
) -> impl IntoElement {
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
                .path(IconName::Inbox.path())
                .size(px(14.5 * ui_scale))
                .text_color(notch_accent_playing()),
        )
        .child(
            div()
                .text_size(px(12.5 * ui_scale))
                .font_weight(FontWeight::MEDIUM)
                .text_color(notch_text_primary())
                .child(format!("已吸入 {ingested_count} 个文件")),
        )
        .child(
            div()
                .text_size(px(11.0 * ui_scale))
                .text_color(notch_text_muted())
                .child(format!("· 共 {total_count}")),
        )
}
