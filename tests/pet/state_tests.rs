use super::*;

#[test]
fn priority_preemption_and_timeout_fallback() {
    let t0 = Instant::now();
    let mut sm = PetStateMachine::new(t0);

    // P4 resting idle with sparse timer (>= 3s)
    let idle = sm.advance(t0);
    assert_eq!(idle.state().pose(), PetPose::Idle);
    assert_eq!(idle.state().frame(), 0);
    let wake = idle.next_wake().expect("idle schedules blink wake");
    assert!(wake >= Duration::from_millis(IDLE_BLINK_MIN_MS));
    assert!(wake <= Duration::from_millis(IDLE_BLINK_MAX_MS));

    // P4 sleep on inactivity
    sm.set_telemetry(10, 40, None, SLEEP_IDLE_SECS, t0);
    assert_eq!(sm.advance(t0).state().pose(), PetPose::Sleep);

    // P3 overload preempts P4 sleep
    sm.set_telemetry(CPU_OVERLOAD_THRESHOLD, 40, None, SLEEP_IDLE_SECS, t0);
    assert_eq!(sm.advance(t0).state().pose(), PetPose::Overload);

    // Memory overload also triggers P3
    sm.set_telemetry(10, MEM_OVERLOAD_THRESHOLD, None, 0, t0);
    assert_eq!(sm.advance(t0).state().pose(), PetPose::Overload);

    // P2 music preempts P3 overload at low FPS (<= 6 FPS)
    sm.set_music_playing(true, t0);
    let music = sm.advance(t0);
    assert_eq!(music.state().pose(), PetPose::Music);
    assert!(music.next_wake().unwrap() <= MUSIC_FRAME_INTERVAL);
    assert!(MUSIC_FRAME_INTERVAL >= Duration::from_millis(166));

    // P1 drag preempts P2 music
    sm.set_drag_active(true, t0);
    assert_eq!(
        sm.advance(t0 + Duration::from_millis(100)).state().pose(),
        PetPose::Drag
    );

    // P1 petting preempts drag
    sm.trigger_pet(t0 + Duration::from_millis(200));
    assert_eq!(
        sm.advance(t0 + Duration::from_millis(300)).state().pose(),
        PetPose::Happy
    );

    // Releasing drag after petting already took over should not extend Happy.
    sm.set_drag_active(false, t0 + Duration::from_millis(250));
    assert_eq!(
        sm.advance(t0 + Duration::from_millis(200) + INTERACTION_DURATION)
            .state()
            .pose(),
        PetPose::Music
    );

    // Stop music -> falls back to P3 overload
    sm.set_music_playing(false, t0 + Duration::from_secs(3));
    assert_eq!(
        sm.advance(t0 + Duration::from_secs(3)).state().pose(),
        PetPose::Overload
    );

    // Clear overload -> falls back to P4 idle
    sm.set_telemetry(15, 45, None, 0, t0 + Duration::from_secs(4));
    assert_eq!(
        sm.advance(t0 + Duration::from_secs(4)).state().pose(),
        PetPose::Idle
    );
}

#[test]
fn gpu_overload_triggers_p3_and_none_preserves_behavior() {
    let t0 = Instant::now();
    let mut sm = PetStateMachine::new(t0);

    // Normal CPU/RAM with unavailable GPU stays Idle
    sm.set_telemetry(20, 40, None, 0, t0);
    assert_eq!(sm.advance(t0).state().pose(), PetPose::Idle);

    // High CPU with unavailable GPU still triggers Overload
    sm.set_telemetry(CPU_OVERLOAD_THRESHOLD, 40, None, 0, t0);
    assert_eq!(sm.advance(t0).state().pose(), PetPose::Overload);

    // Below GPU threshold stays Idle
    sm.set_telemetry(20, 40, Some(GPU_OVERLOAD_THRESHOLD - 1), 0, t0);
    assert_eq!(sm.advance(t0).state().pose(), PetPose::Idle);

    // GPU overload triggers P3 even when CPU/RAM are normal
    sm.set_telemetry(20, 40, Some(GPU_OVERLOAD_THRESHOLD), 0, t0);
    assert_eq!(sm.advance(t0).state().pose(), PetPose::Overload);
}

#[test]
fn idle_blink_triggers_and_returns_to_rest() {
    let t0 = Instant::now();
    let mut sm = PetStateMachine::new(t0);
    let first_wake = sm.advance(t0).next_wake().expect("scheduled blink");
    let blink_start = t0 + first_wake;

    let blinking = sm.advance(blink_start);
    assert_eq!(blinking.state().pose(), PetPose::Idle);
    assert!(blinking.state().frame() == 1 || blinking.state().frame() == 2);
    assert_eq!(blinking.next_wake(), Some(IDLE_BLINK_DURATION));

    let rested = sm.advance(blink_start + IDLE_BLINK_DURATION);
    assert_eq!(rested.state().pose(), PetPose::Idle);
    assert_eq!(rested.state().frame(), 0);
    assert!(rested.next_wake().unwrap() >= Duration::from_millis(IDLE_BLINK_MIN_MS));
}

#[test]
fn agent_mood_triggers_p1_alerts_and_low_freq_working_pose() {
    let t0 = Instant::now();
    let mut sm = PetStateMachine::new(t0);

    sm.set_agent_mood(Some(PetAgentMood::Working), t0);
    let working = sm.advance(t0);
    assert_eq!(working.state().pose(), PetPose::Idle);
    assert_eq!(working.next_wake(), Some(AGENT_WORKING_FRAME_INTERVAL));
    assert!(AGENT_WORKING_FRAME_INTERVAL >= Duration::from_millis(500));

    // Waiting triggers P1 alert (Drag wide-eyed pose)
    sm.set_agent_mood(Some(PetAgentMood::Waiting), t0 + Duration::from_secs(1));
    assert_eq!(
        sm.advance(t0 + Duration::from_secs(1)).state().pose(),
        PetPose::Drag
    );

    // Done triggers P1 Happy alert and falls back to Idle after INTERACTION_DURATION
    sm.set_agent_mood(Some(PetAgentMood::Done), t0 + Duration::from_secs(4));
    assert_eq!(
        sm.advance(t0 + Duration::from_secs(4)).state().pose(),
        PetPose::Happy
    );
    assert_eq!(
        sm.advance(t0 + Duration::from_secs(4) + INTERACTION_DURATION)
            .state()
            .pose(),
        PetPose::Idle
    );

    // Error displays Overload alert when idle
    sm.set_agent_mood(Some(PetAgentMood::Error), t0 + Duration::from_secs(8));
    assert_eq!(
        sm.advance(t0 + Duration::from_secs(8)).state().pose(),
        PetPose::Overload
    );
}
