use std::time::Duration;

use core_state::PinFeedbackKind;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AsyncApp, Context, FontWeight, IntoElement, ParentElement as _, Styled as _, Task, div, px, svg,
};

use crate::theme::{notch_pin_accent, notch_pin_warning, notch_text_primary, notch_text_secondary};

use super::NotchView;

/// Display duration for the brief Always-on-Top feedback capsule in `notch_win`.
pub(super) const PIN_FEEDBACK_DURATION: Duration = Duration::from_millis(1800);

/// Payload currently shown inside the notch pin-feedback capsule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PinNotchFeedback {
    pub(super) kind: PinFeedbackKind,
    pub(super) message: String,
}

/// Local `NotchView` timer state managing the 1.8s pin-window feedback capsule.
#[derive(Default)]
pub(super) struct PinNotchState {
    active: Option<PinNotchFeedback>,
    _timer_task: Option<Task<()>>,
}

impl PinNotchState {
    pub(super) fn active(&self) -> Option<&PinNotchFeedback> {
        self.active.as_ref()
    }

    pub(super) fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub(super) fn show_feedback(
        &mut self,
        kind: PinFeedbackKind,
        message: String,
        cx: &mut Context<NotchView>,
    ) {
        self.active = Some(PinNotchFeedback { kind, message });
        self._timer_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            cx.background_executor().timer(PIN_FEEDBACK_DURATION).await;
            let _ = this.update(cx, |view, cx| {
                view.clear_pin_feedback();
                cx.notify();
            });
        }));
    }

    pub(super) fn clear(&mut self) {
        self.active = None;
        self._timer_task = None;
    }
}

/// Renders the brief `1.8s` pin-window feedback capsule (`已置顶 · <标题>` / `管理员窗口无法置顶`).
pub(super) fn render_pin_feedback(feedback: &PinNotchFeedback, ui_scale: f32) -> impl IntoElement {
    let (icon, icon_color, text_color) = match feedback.kind {
        PinFeedbackKind::Pinned => (IconName::StarFill, notch_pin_accent(), notch_text_primary()),
        PinFeedbackKind::Unpinned => (
            IconName::WindowRestore,
            notch_text_secondary(),
            notch_text_primary(),
        ),
        PinFeedbackKind::AccessDenied | PinFeedbackKind::Error => (
            IconName::TriangleAlert,
            notch_pin_warning(),
            notch_text_primary(),
        ),
    };

    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(7.0 * ui_scale))
        .px(px(14.0 * ui_scale))
        .pt(px(2.0 * ui_scale))
        .pb(px(3.0 * ui_scale))
        .child(
            svg()
                .path(icon.path())
                .size(px(14.0 * ui_scale))
                .flex_shrink_0()
                .text_color(icon_color),
        )
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(12.2 * ui_scale))
                .font_weight(FontWeight::MEDIUM)
                .text_color(text_color)
                .child(feedback.message.clone()),
        )
}
