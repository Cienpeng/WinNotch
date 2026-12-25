use super::*;

#[test]
fn defaults_match_spec() {
    let state = AppState::new();
    assert_eq!(state.config().avoid_mode(), AvoidMode::Smart);
    assert_eq!(state.config().idle_mode(), IdleMode::MinimalNotch);
    assert_eq!(state.config().ui_scale(), UiScale::default());
    assert!(!state.config().dark_mode());
    assert!(state.config().ignore_browser_sessions());
    assert!((state.config().ui_scale_factor() - 1.0).abs() < f32::EPSILON);
    assert_eq!(state.notch_state(), NotchState::Idle);
    #[cfg(debug_assertions)]
    assert_eq!(state.debug_notch_override(), None);
    assert_eq!(state.avoid_stage(), NotchAvoidStage::Visible);
    assert!(!state.is_sidebar_open());
    assert!(!state.is_launcher_open());
    assert_eq!(state.blackhole_count(), 0);
    assert!(!state.is_blackhole_drag_active());
}

#[test]
fn mutations_report_changes_accurately() {
    let mut state = AppState::new();
    assert!(!state.set_avoid_mode(AvoidMode::Smart));
    assert!(state.set_avoid_mode(AvoidMode::GhostAvoid));
    assert_eq!(state.config().avoid_mode(), AvoidMode::GhostAvoid);

    assert!(!state.set_avoid_stage(NotchAvoidStage::Visible));
    assert!(state.set_avoid_stage(NotchAvoidStage::GhostRetracted));
    assert_eq!(state.avoid_stage(), NotchAvoidStage::GhostRetracted);

    assert!(!state.set_notch_state(NotchState::Idle));
    assert!(state.set_notch_state(NotchState::MediaPlaying));
    assert_eq!(state.notch_state(), NotchState::MediaPlaying);

    #[cfg(debug_assertions)]
    {
        assert!(state.set_debug_notch_override(Some(NotchState::MediaPaused)));
        assert_eq!(state.notch_state(), NotchState::MediaPaused);
        assert!(!state.set_live_notch_state(NotchState::Idle));
        assert_eq!(state.notch_state(), NotchState::MediaPaused);
        assert!(state.set_feature_enabled(FeatureId::MediaLyrics, false));
        assert_eq!(state.notch_state(), NotchState::Idle);
        assert!(state.set_feature_enabled(FeatureId::MediaLyrics, true));
        assert_eq!(state.notch_state(), NotchState::MediaPaused);
        assert!(state.set_debug_notch_override(None));
        assert_eq!(state.notch_state(), NotchState::Idle);
    }

    assert!(!state.set_idle_mode(IdleMode::MinimalNotch));
    assert!(state.set_idle_mode(IdleMode::SystemBar));
    assert_eq!(state.config().idle_mode(), IdleMode::SystemBar);

    assert!(!state.set_ui_scale(UiScale::default()));
    assert!(state.set_ui_scale(UiScale::from_tenths(12)));
    assert_eq!(state.config().ui_scale(), UiScale::from_tenths(12));
    assert!((state.config().ui_scale_factor() - 1.2).abs() < 1e-6);

    assert!(!state.set_dark_mode(false));
    assert!(state.set_dark_mode(true));
    assert!(state.config().dark_mode());

    assert!(!state.set_ignore_browser_sessions(true));
    assert!(state.set_ignore_browser_sessions(false));
    assert!(!state.config().ignore_browser_sessions());

    assert!(state.toggle_sidebar());
    assert!(state.is_sidebar_open());
    assert!(!state.set_sidebar_open(true));
    assert!(state.set_sidebar_open(false));
    assert!(!state.is_sidebar_open());

    assert!(state.toggle_launcher());
    assert!(state.is_launcher_open());
    assert!(!state.set_launcher_open(true));
    assert!(state.set_launcher_open(false));
    assert!(!state.is_launcher_open());

    assert!(!state.set_blackhole_count(0));
    assert!(state.set_blackhole_count(3));
    assert_eq!(state.blackhole_count(), 3);

    assert!(!state.set_blackhole_drag_active(false));
    assert!(state.set_blackhole_drag_active(true));
    assert!(state.is_blackhole_drag_active());
}
