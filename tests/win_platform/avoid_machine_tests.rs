use super::*;

fn sample_input(mode: AvoidMode, cursor: PhysicalPoint) -> AvoidInput {
    let hit = PhysicalRect::new(850, 0, 220, 38);
    let prox = hit.inflate(8, 8);
    let hotzone = PhysicalRect::new(0, 0, 1920, 5);
    AvoidInput::new(mode, cursor, hit, prox, hotzone)
}

#[test]
fn always_visible_requires_150ms_dwell_and_passes_through_outside() {
    let mut machine = AvoidStateMachine::new();
    let t0 = Instant::now();

    let outside = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(100, 10)),
        t0,
    );
    assert!(outside.is_window_visible());
    assert!(outside.is_click_through());
    assert_eq!(outside.stage(), NotchAvoidStage::Visible);

    let inside_fast = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(900, 15)),
        t0 + Duration::from_millis(50),
    );
    assert!(!inside_fast.is_click_through());
    assert_eq!(inside_fast.stage(), NotchAvoidStage::Visible);

    let inside_dwell = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(900, 15)),
        t0 + Duration::from_millis(210),
    );
    assert!(!inside_dwell.is_click_through());
    assert_eq!(inside_dwell.stage(), NotchAvoidStage::HoverExpanded);
}

#[test]
fn ghost_avoid_retracts_on_approach_unless_alt_held() {
    let mut machine = AvoidStateMachine::new();
    let t0 = Instant::now();

    let approach = machine.evaluate(
        sample_input(AvoidMode::GhostAvoid, PhysicalPoint::new(845, 10)),
        t0,
    );
    assert!(approach.is_window_visible());
    assert!(approach.is_click_through());
    assert_eq!(approach.stage(), NotchAvoidStage::GhostRetracted);

    let alt_inside = machine.evaluate(
        sample_input(AvoidMode::GhostAvoid, PhysicalPoint::new(900, 10)).with_alt_pressed(true),
        t0 + Duration::from_millis(10),
    );
    assert!(!alt_inside.is_click_through());
    assert_eq!(alt_inside.stage(), NotchAvoidStage::Visible);
}

#[test]
fn smart_switches_between_always_visible_and_ghost_avoid() {
    let mut machine = AvoidStateMachine::new();
    let t0 = Instant::now();

    let normal = machine.evaluate(
        sample_input(AvoidMode::Smart, PhysicalPoint::new(900, 10))
            .with_foreground_maximized(false),
        t0,
    );
    assert!(!normal.is_click_through());

    let maximized = machine.evaluate(
        sample_input(AvoidMode::Smart, PhysicalPoint::new(900, 10)).with_foreground_maximized(true),
        t0 + Duration::from_millis(20),
    );
    assert!(maximized.is_click_through());
    assert_eq!(maximized.stage(), NotchAvoidStage::GhostRetracted);
}

#[test]
fn fullscreen_and_drag_wake_overrides_take_priority() {
    let mut machine = AvoidStateMachine::new();
    let t0 = Instant::now();

    let ghost_click = machine.evaluate(
        sample_input(AvoidMode::GhostAvoid, PhysicalPoint::new(900, 2)).with_left_button_down(true),
        t0,
    );
    assert!(ghost_click.is_window_visible());
    assert!(ghost_click.is_click_through());
    assert_eq!(ghost_click.stage(), NotchAvoidStage::GhostRetracted);

    let _ = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(200, 300))
            .with_left_button_down(false),
        t0 + Duration::from_millis(10),
    );
    let _ = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(200, 300))
            .with_left_button_down(true),
        t0 + Duration::from_millis(20),
    );
    let drag_hotzone_outside = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(500, 2))
            .with_left_button_down(true),
        t0 + Duration::from_millis(40),
    );
    assert!(drag_hotzone_outside.is_window_visible());
    assert!(!drag_hotzone_outside.is_click_through());
    assert_eq!(drag_hotzone_outside.stage(), NotchAvoidStage::DragWake);

    let drag_inside_hit = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(900, 2))
            .with_left_button_down(true),
        t0 + Duration::from_millis(60),
    );
    assert!(drag_inside_hit.is_window_visible());
    assert!(!drag_inside_hit.is_click_through());
    assert_eq!(drag_inside_hit.stage(), NotchAvoidStage::DragWake);

    let alt_ghost_drag = machine.evaluate(
        sample_input(AvoidMode::GhostAvoid, PhysicalPoint::new(900, 2))
            .with_left_button_down(true)
            .with_alt_pressed(true),
        t0 + Duration::from_millis(80),
    );
    assert!(alt_ghost_drag.is_window_visible());
    assert!(!alt_ghost_drag.is_click_through());
    assert_eq!(alt_ghost_drag.stage(), NotchAvoidStage::DragWake);

    let fullscreen = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(900, 2))
            .with_left_button_down(true)
            .with_fullscreen_active(true),
        t0 + Duration::from_millis(100),
    );
    assert!(!fullscreen.is_window_visible());
    assert!(fullscreen.is_click_through());
    assert_eq!(fullscreen.stage(), NotchAvoidStage::FullscreenHidden);
}

#[test]
fn notch_hidden_forces_click_through() {
    let mut machine = AvoidStateMachine::new();
    let t0 = Instant::now();

    let hidden = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(900, 15))
            .with_notch_hidden(true)
            .with_alt_pressed(true),
        t0,
    );
    assert!(hidden.is_window_visible());
    assert!(hidden.is_click_through());
    assert_eq!(hidden.stage(), NotchAvoidStage::Visible);
}

#[test]
fn cursor_outside_hit_rect_always_click_through() {
    let mut machine = AvoidStateMachine::new();
    let t0 = Instant::now();

    let _ = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(920, 20)),
        t0,
    );
    let pressed_inside = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(920, 20))
            .with_left_button_down(true),
        t0 + Duration::from_millis(200),
    );
    assert!(!pressed_inside.is_click_through());
    assert_eq!(pressed_inside.stage(), NotchAvoidStage::HoverExpanded);

    let dragged_outside = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(400, 200))
            .with_left_button_down(true),
        t0 + Duration::from_millis(220),
    );
    assert!(dragged_outside.is_click_through());
    assert_eq!(dragged_outside.stage(), NotchAvoidStage::HoverExpanded);
}

#[test]
fn clicking_inside_hover_expanded_notch_does_not_trigger_drag_wake() {
    let mut machine = AvoidStateMachine::new();
    let t0 = Instant::now();

    let _ = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(920, 20)),
        t0,
    );
    let expanded = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(920, 20)),
        t0 + Duration::from_millis(200),
    );
    assert_eq!(expanded.stage(), NotchAvoidStage::HoverExpanded);
    assert!(!expanded.is_click_through());

    let pressed = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(920, 20))
            .with_left_button_down(true),
        t0 + Duration::from_millis(233),
    );
    assert_eq!(pressed.stage(), NotchAvoidStage::HoverExpanded);
    assert!(!pressed.is_click_through());

    let released = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(920, 20))
            .with_left_button_down(false),
        t0 + Duration::from_millis(266),
    );
    assert_eq!(released.stage(), NotchAvoidStage::HoverExpanded);
    assert!(!released.is_click_through());
}

#[test]
fn external_drag_into_notch_triggers_drag_wake() {
    let mut machine = AvoidStateMachine::new();
    let t0 = Instant::now();

    let outside_down = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(200, 300))
            .with_left_button_down(true),
        t0,
    );
    assert_eq!(outside_down.stage(), NotchAvoidStage::Visible);

    let dragged_into_notch = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(920, 20))
            .with_left_button_down(true),
        t0 + Duration::from_millis(40),
    );
    assert_eq!(dragged_into_notch.stage(), NotchAvoidStage::DragWake);
    assert!(!dragged_into_notch.is_click_through());
}

#[test]
fn external_drag_overrides_ghost_avoid_and_recovers_after_release_or_leave() {
    let mut machine = AvoidStateMachine::new();
    let t0 = Instant::now();
    let drop_zone = PhysicalRect::new(760, 0, 400, 120);

    let start = machine.evaluate(
        sample_input(AvoidMode::GhostAvoid, PhysicalPoint::new(500, 400))
            .with_drop_zone_rect(drop_zone)
            .with_left_button_down(true),
        t0,
    );
    assert_eq!(start.stage(), NotchAvoidStage::Visible);
    assert!(start.is_click_through());

    let enter_hotzone = machine.evaluate(
        sample_input(AvoidMode::GhostAvoid, PhysicalPoint::new(960, 4))
            .with_drop_zone_rect(drop_zone)
            .with_left_button_down(true),
        t0 + Duration::from_millis(20),
    );
    assert_eq!(enter_hotzone.stage(), NotchAvoidStage::DragWake);
    assert!(!enter_hotzone.is_click_through());

    let inside_expanded_drop = machine.evaluate(
        sample_input(AvoidMode::GhostAvoid, PhysicalPoint::new(960, 90))
            .with_drop_zone_rect(drop_zone)
            .with_left_button_down(true),
        t0 + Duration::from_millis(40),
    );
    assert_eq!(inside_expanded_drop.stage(), NotchAvoidStage::DragWake);
    assert!(!inside_expanded_drop.is_click_through());

    let dragged_out = machine.evaluate(
        sample_input(AvoidMode::GhostAvoid, PhysicalPoint::new(400, 300))
            .with_drop_zone_rect(drop_zone)
            .with_left_button_down(true),
        t0 + Duration::from_millis(60),
    );
    assert_eq!(dragged_out.stage(), NotchAvoidStage::Visible);
    assert!(dragged_out.is_click_through());

    let re_enter_and_release = machine.evaluate(
        sample_input(AvoidMode::GhostAvoid, PhysicalPoint::new(960, 4))
            .with_drop_zone_rect(drop_zone)
            .with_left_button_down(true),
        t0 + Duration::from_millis(80),
    );
    assert_eq!(re_enter_and_release.stage(), NotchAvoidStage::DragWake);
    assert!(!re_enter_and_release.is_click_through());

    let released = machine.evaluate(
        sample_input(AvoidMode::GhostAvoid, PhysicalPoint::new(960, 4))
            .with_drop_zone_rect(drop_zone)
            .with_left_button_down(false),
        t0 + Duration::from_millis(100),
    );
    assert_eq!(released.stage(), NotchAvoidStage::GhostRetracted);
    assert!(released.is_click_through());
}

#[test]
fn internal_drag_out_suppresses_drag_wake_and_restores_cleanly() {
    let mut machine = AvoidStateMachine::new();
    let t0 = Instant::now();

    let suppressed = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(960, 2))
            .with_left_button_down(true)
            .with_internal_drag_out(true),
        t0,
    );
    assert_eq!(suppressed.stage(), NotchAvoidStage::Visible);
    assert!(suppressed.is_click_through());

    let released = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(500, 400))
            .with_left_button_down(false)
            .with_internal_drag_out(false),
        t0 + Duration::from_millis(20),
    );
    assert_eq!(released.stage(), NotchAvoidStage::Visible);

    let new_press_outside = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(500, 400))
            .with_left_button_down(true)
            .with_internal_drag_out(false),
        t0 + Duration::from_millis(30),
    );
    assert_eq!(new_press_outside.stage(), NotchAvoidStage::Visible);

    let external_drag = machine.evaluate(
        sample_input(AvoidMode::AlwaysVisible, PhysicalPoint::new(960, 2))
            .with_left_button_down(true)
            .with_internal_drag_out(false),
        t0 + Duration::from_millis(40),
    );
    assert_eq!(external_drag.stage(), NotchAvoidStage::DragWake);
    assert!(!external_drag.is_click_through());
}
