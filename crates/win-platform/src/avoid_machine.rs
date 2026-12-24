use std::time::{Duration, Instant};

use core_state::{AvoidMode, NotchAvoidStage};

use crate::{PhysicalPoint, PhysicalRect};

/// Hover dwell required before `AlwaysVisible` expands notch interactions (AGENT.md 4.3).
pub const HOVER_EXPAND_DELAY: Duration = Duration::from_millis(150);

/// Logical height of the top-edge drag-wake strip (AGENT.md 4.3).
pub const DRAG_WAKE_HOTZONE_LOGICAL_PX: f32 = 5.0;

/// Extra logical padding around `NotchHitRect` used by `GhostAvoid` proximity detection.
pub const GHOST_PROXIMITY_PAD_LOGICAL_PX: f32 = 8.0;

/// Snapshot of pointer, modifier, and window state evaluated on each avoidance tick.
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub struct AvoidInput {
    pub mode: AvoidMode,
    pub cursor: PhysicalPoint,
    pub hit_rect: PhysicalRect,
    pub proximity_rect: PhysicalRect,
    pub top_hotzone: PhysicalRect,
    pub drop_zone_rect: PhysicalRect,
    pub alt_pressed: bool,
    pub left_button_down: bool,
    pub ole_drag_active: bool,
    pub internal_drag_out: bool,
    pub fullscreen_active: bool,
    pub foreground_maximized: bool,
    pub notch_hidden: bool,
}

impl AvoidInput {
    /// Constructs an [`AvoidInput`] with default override flags cleared.
    pub fn new(
        mode: AvoidMode,
        cursor: PhysicalPoint,
        hit_rect: PhysicalRect,
        proximity_rect: PhysicalRect,
        top_hotzone: PhysicalRect,
    ) -> Self {
        Self {
            mode,
            cursor,
            hit_rect,
            proximity_rect,
            top_hotzone,
            drop_zone_rect: hit_rect,
            alt_pressed: false,
            left_button_down: false,
            ole_drag_active: false,
            internal_drag_out: false,
            fullscreen_active: false,
            foreground_maximized: false,
            notch_hidden: false,
        }
    }

    /// Sets the expanded drop-zone bounds used to keep `DragWake` alive while dragging inside it.
    pub fn with_drop_zone_rect(mut self, rect: PhysicalRect) -> Self {
        self.drop_zone_rect = rect;
        self
    }

    /// Sets whether an OLE `IDropTarget` drag session is currently hovering inside `notch_win`.
    pub fn with_ole_drag_active(mut self, active: bool) -> Self {
        self.ole_drag_active = active;
        self
    }

    /// Sets whether WinNotch itself is running an internal `DoDragDrop` file drag-out session.
    pub fn with_internal_drag_out(mut self, active: bool) -> Self {
        self.internal_drag_out = active;
        self
    }

    /// Sets whether the `Alt` key is currently held down.
    pub fn with_alt_pressed(mut self, pressed: bool) -> Self {
        self.alt_pressed = pressed;
        self
    }

    /// Sets whether the primary mouse button is currently held down.
    pub fn with_left_button_down(mut self, down: bool) -> Self {
        self.left_button_down = down;
        self
    }

    /// Sets whether a fullscreen exclusive/borderless application is active.
    pub fn with_fullscreen_active(mut self, active: bool) -> Self {
        self.fullscreen_active = active;
        self
    }

    /// Sets whether the foreground external window is currently maximized.
    pub fn with_foreground_maximized(mut self, maximized: bool) -> Self {
        self.foreground_maximized = maximized;
        self
    }

    /// Sets whether the notch is explicitly set to `NotchState::Hidden`.
    pub fn with_notch_hidden(mut self, hidden: bool) -> Self {
        self.notch_hidden = hidden;
        self
    }
}

/// Output decision produced by [`AvoidStateMachine::evaluate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AvoidDecision {
    window_visible: bool,
    click_through: bool,
    stage: NotchAvoidStage,
}

impl AvoidDecision {
    fn new(window_visible: bool, click_through: bool, stage: NotchAvoidStage) -> Self {
        Self {
            window_visible,
            click_through,
            stage,
        }
    }

    /// Whether `notch_win` should be visible on screen.
    pub fn is_window_visible(self) -> bool {
        self.window_visible
    }

    /// Whether `WS_EX_TRANSPARENT` should be enabled on `notch_win`.
    pub fn is_click_through(self) -> bool {
        self.click_through
    }

    /// Resulting presentation stage for `NotchView`.
    pub fn stage(self) -> NotchAvoidStage {
        self.stage
    }
}

/// Stateful evaluator for `AlwaysVisible`, `GhostAvoid`, `Smart`, `FullscreenSilent`, and `DragWake`.
#[derive(Debug, Default)]
pub struct AvoidStateMachine {
    hover_since: Option<Instant>,
    was_left_button_down: bool,
    was_hovering_notch: bool,
    in_notch_press: bool,
    external_drag: bool,
    in_drag_wake: bool,
}

impl AvoidStateMachine {
    /// Creates a new [`AvoidStateMachine`] with no active hover dwell timer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates the next window visibility, click-through state, and notch avoid stage.
    pub fn evaluate(&mut self, input: AvoidInput, now: Instant) -> AvoidDecision {
        if input.fullscreen_active {
            self.reset_pointer_tracking(input.left_button_down);
            return AvoidDecision::new(false, true, NotchAvoidStage::FullscreenHidden);
        }

        if input.notch_hidden {
            self.reset_pointer_tracking(input.left_button_down);
            return AvoidDecision::new(true, true, NotchAvoidStage::Visible);
        }

        if input.internal_drag_out {
            self.reset_pointer_tracking(input.left_button_down);
            return AvoidDecision::new(true, true, NotchAvoidStage::Visible);
        }

        let in_hit_rect = input.hit_rect.contains(input.cursor.x, input.cursor.y);
        let in_hotzone = input.top_hotzone.contains(input.cursor.x, input.cursor.y);
        let in_drop_zone = input
            .drop_zone_rect
            .contains(input.cursor.x, input.cursor.y);
        let use_ghost = match input.mode {
            AvoidMode::AlwaysVisible => false,
            AvoidMode::GhostAvoid => true,
            AvoidMode::Smart => input.foreground_maximized,
        };
        let ghost_blocking = use_ghost && !input.alt_pressed;

        if !input.left_button_down {
            self.was_left_button_down = false;
            self.in_notch_press = false;
            self.external_drag = false;
            self.in_drag_wake = false;
        } else if !self.was_left_button_down {
            self.was_left_button_down = true;
            if !ghost_blocking
                && ((self.was_hovering_notch && in_hit_rect) || (in_hit_rect && !in_hotzone))
            {
                self.in_notch_press = true;
                self.external_drag = false;
            } else if !in_hotzone && (ghost_blocking || !in_hit_rect) {
                self.external_drag = true;
                self.in_notch_press = false;
            } else {
                self.in_notch_press = false;
                self.external_drag = false;
            }
        }

        // Highest-priority non-fullscreen override: DragWake overrides GhostAvoid/Smart/AutoHide
        // and immediately disables WS_EX_TRANSPARENT so OLE DragEnter can reach notch_win.
        let in_drag_region = in_hotzone
            || (!ghost_blocking && in_hit_rect)
            || ((self.in_drag_wake || input.ole_drag_active) && (in_hit_rect || in_drop_zone));
        let drag_wake_triggered = input.left_button_down
            && ((self.external_drag && in_drag_region)
                || (input.ole_drag_active && (in_hotzone || in_hit_rect || in_drop_zone)));
        if drag_wake_triggered {
            self.in_drag_wake = true;
            self.hover_since = None;
            self.was_hovering_notch = false;
            return AvoidDecision::new(true, false, NotchAvoidStage::DragWake);
        }
        self.in_drag_wake = false;

        if ghost_blocking {
            self.hover_since = None;
            self.was_hovering_notch = false;
            self.in_notch_press = false;
            let near_notch = in_hit_rect
                || input
                    .proximity_rect
                    .contains(input.cursor.x, input.cursor.y);
            let stage = if near_notch {
                NotchAvoidStage::GhostRetracted
            } else {
                NotchAvoidStage::Visible
            };
            return AvoidDecision::new(true, true, stage);
        }

        if self.in_notch_press {
            if in_hit_rect {
                let decision = self.evaluate_hover_dwell(now);
                self.was_hovering_notch = true;
                return decision;
            }
            let stage = self.evaluate_hover_dwell(now).stage();
            self.was_hovering_notch = false;
            return AvoidDecision::new(true, true, stage);
        }

        if in_hit_rect {
            let decision = self.evaluate_hover_dwell(now);
            self.was_hovering_notch = true;
            decision
        } else {
            self.hover_since = None;
            self.was_hovering_notch = false;
            AvoidDecision::new(true, true, NotchAvoidStage::Visible)
        }
    }

    fn reset_pointer_tracking(&mut self, left_button_down: bool) {
        self.hover_since = None;
        self.was_hovering_notch = false;
        self.in_notch_press = false;
        self.external_drag = false;
        self.in_drag_wake = false;
        self.was_left_button_down = left_button_down;
    }

    fn evaluate_hover_dwell(&mut self, now: Instant) -> AvoidDecision {
        let since = *self.hover_since.get_or_insert(now);
        let stage = if now.saturating_duration_since(since) >= HOVER_EXPAND_DELAY {
            NotchAvoidStage::HoverExpanded
        } else {
            NotchAvoidStage::Visible
        };
        AvoidDecision::new(true, false, stage)
    }
}

#[cfg(test)]
#[path = "../../../tests/win_platform/avoid_machine_tests.rs"]
mod tests;
