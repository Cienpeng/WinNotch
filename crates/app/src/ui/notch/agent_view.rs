use std::time::Duration;

use agent_status::{ActiveAgentView, AgentState};
use gpui_kit::{
    AsyncApp, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Task, div, px,
};

use crate::theme::{
    PET_NOTCH_SIZE, notch_agent_done, notch_agent_error, notch_agent_waiting, notch_agent_working,
    notch_text_primary,
};

use crate::ui::common::ClickCallback;

use super::NotchView;
use super::idle_view::{PetSlotProps, render_clickable_pet};

/// Low-frequency breathing cadence for the `Working` status dot (never 60 FPS).
const WORKING_PULSE_INTERVAL: Duration = Duration::from_millis(850);

/// Local `NotchView` state tracking the active agent snapshot and sparse working-dot pulse.
pub(super) struct AgentNotchState {
    active: Option<ActiveAgentView>,
    pulse_dim: bool,
    _pulse_task: Option<Task<()>>,
}

impl AgentNotchState {
    pub(super) fn new(active: Option<ActiveAgentView>) -> Self {
        Self {
            active,
            pulse_dim: false,
            _pulse_task: None,
        }
    }

    pub(super) fn active(&self) -> Option<&ActiveAgentView> {
        self.active.as_ref()
    }

    pub(super) fn pulse_dim(&self) -> bool {
        self.pulse_dim
    }

    pub(super) fn set_active(
        &mut self,
        next: Option<ActiveAgentView>,
        cx: &mut Context<NotchView>,
    ) {
        let state_changed = self.active.as_ref().map(ActiveAgentView::state)
            != next.as_ref().map(ActiveAgentView::state);
        self.active = next;
        if state_changed {
            self.pulse_dim = false;
        }
        if self.active.is_none() {
            self.sync_pulse_timer(false, cx);
        }
    }

    pub(super) fn sync_pulse_timer(&mut self, visible: bool, cx: &mut Context<NotchView>) {
        let should_pulse = visible
            && self
                .active
                .as_ref()
                .is_some_and(|a| a.state() == AgentState::Working);
        if !should_pulse {
            self._pulse_task = None;
            self.pulse_dim = false;
            return;
        }
        if self._pulse_task.is_some() {
            return;
        }
        self._pulse_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            loop {
                cx.background_executor().timer(WORKING_PULSE_INTERVAL).await;
                let alive = this.update(cx, |view, cx| {
                    if view.toggle_agent_pulse() {
                        cx.notify();
                        true
                    } else {
                        false
                    }
                });
                if !matches!(alive, Ok(true)) {
                    break;
                }
            }
        }));
    }

    pub(super) fn toggle_pulse(&mut self) -> bool {
        let working = self
            .active
            .as_ref()
            .is_some_and(|a| a.state() == AgentState::Working);
        if !working {
            self._pulse_task = None;
            self.pulse_dim = false;
            return false;
        }
        self.pulse_dim = !self.pulse_dim;
        true
    }
}

/// Renders the compact standby agent status strip with colored indicator dot and click-to-dismiss.
pub(super) fn render_agent_status_bar(
    active: &ActiveAgentView,
    pulse_dim: bool,
    pet: PetSlotProps<'_>,
    ui_scale: f32,
    on_pet_click: impl FnOnce() -> ClickCallback,
    on_dismiss: ClickCallback,
) -> impl IntoElement {
    let dot_color = match active.state() {
        AgentState::Working => {
            let base = notch_agent_working();
            if pulse_dim { base.opacity(0.42) } else { base }
        }
        AgentState::Waiting => notch_agent_waiting(),
        AgentState::Done => notch_agent_done(),
        AgentState::Error => notch_agent_error(),
        AgentState::Idle => notch_agent_working().opacity(0.4),
    };

    let mut row = div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0 * ui_scale))
        .px(px(12.0 * ui_scale))
        .pt(px(2.0 * ui_scale))
        .pb(px(3.0 * ui_scale));

    if pet.enabled {
        row = row.child(render_clickable_pet(
            "idle-agent-pet",
            pet,
            (PET_NOTCH_SIZE - 2.0) * ui_scale,
            on_pet_click(),
        ));
    }

    let status_pill = div()
        .id("idle-agent-status-dismiss")
        .flex_1()
        .min_w_0()
        .h(px(26.0 * ui_scale))
        .cursor_pointer()
        .rounded_full()
        .px(px(8.0 * ui_scale))
        .hover(|s| s.bg(gpui_kit::rgba(0xFFFFFF14)))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(7.0 * ui_scale))
        .on_click(on_dismiss)
        .child(
            div()
                .w(px(7.5 * ui_scale))
                .h(px(7.5 * ui_scale))
                .flex_shrink_0()
                .rounded_full()
                .bg(dot_color),
        )
        .child(
            div()
                .text_size(px(12.0 * ui_scale))
                .font_weight(FontWeight::MEDIUM)
                .text_color(notch_text_primary())
                .whitespace_nowrap()
                .truncate()
                .child(active.notch_label()),
        );

    row.child(status_pill)
}
