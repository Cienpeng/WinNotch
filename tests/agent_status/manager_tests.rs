use super::*;

fn ev(agent: AgentKind, state: AgentState, session: &str) -> AgentEvent {
    AgentEvent::new(agent, state, Some(session.to_owned()), None)
}

#[test]
fn arbitrates_priority_waiting_error_working_done_and_dismiss() {
    let t0 = Instant::now();
    let mut mgr = AgentStatusManager::new(15, 300);

    let a = mgr
        .apply_event(ev(AgentKind::Antigravity, AgentState::Done, "a1"), t0)
        .expect("done visible");
    assert_eq!(a.state(), AgentState::Done);

    let b = mgr
        .apply_event(
            ev(AgentKind::Codex, AgentState::Working, "c1"),
            t0 + Duration::from_secs(1),
        )
        .expect("working beats done");
    assert_eq!(b.agent(), AgentKind::Codex);
    assert_eq!(b.state(), AgentState::Working);

    let c = mgr
        .apply_event(
            ev(AgentKind::ClaudeCode, AgentState::Error, "cl1"),
            t0 + Duration::from_secs(2),
        )
        .expect("error beats working");
    assert_eq!(c.agent(), AgentKind::ClaudeCode);
    assert_eq!(c.state(), AgentState::Error);

    let d = mgr
        .apply_event(
            ev(AgentKind::Codex, AgentState::Waiting, "c2"),
            t0 + Duration::from_secs(3),
        )
        .expect("waiting beats error");
    assert_eq!(d.agent(), AgentKind::Codex);
    assert_eq!(d.state(), AgentState::Waiting);

    let after_dismiss = mgr
        .dismiss_active(t0 + Duration::from_secs(4))
        .expect("falls back to error");
    assert_eq!(after_dismiss.agent(), AgentKind::ClaudeCode);
    assert_eq!(after_dismiss.state(), AgentState::Error);

    let after_idle = mgr
        .apply_event(
            ev(AgentKind::ClaudeCode, AgentState::Idle, "cl1"),
            t0 + Duration::from_secs(5),
        )
        .expect("falls back to working");
    assert_eq!(after_idle.agent(), AgentKind::Codex);
    assert_eq!(after_idle.state(), AgentState::Working);
}

#[test]
fn expires_done_and_stale_working_sessions_automatically() {
    let t0 = Instant::now();
    let mut mgr = AgentStatusManager::new(15, 300);

    mgr.apply_event(ev(AgentKind::Antigravity, AgentState::Done, "d1"), t0);
    assert_eq!(mgr.next_expiry(), Some(t0 + Duration::from_secs(15)));
    assert!(mgr.active_view(t0 + Duration::from_secs(14)).is_some());
    assert!(mgr.prune_expired(t0 + Duration::from_secs(15)));
    assert!(mgr.active_view(t0 + Duration::from_secs(15)).is_none());

    mgr.apply_event(
        ev(AgentKind::ClaudeCode, AgentState::Working, "w1"),
        t0 + Duration::from_secs(20),
    );
    assert!(mgr.active_view(t0 + Duration::from_secs(319)).is_some());
    assert!(mgr.prune_expired(t0 + Duration::from_secs(320)));
    assert!(mgr.active_view(t0 + Duration::from_secs(320)).is_none());
}

#[test]
fn expires_stale_waiting_and_error_and_caps_sessions_and_strings() {
    let t0 = Instant::now();
    let mut mgr = AgentStatusManager::new(10, 60);

    mgr.apply_event(ev(AgentKind::ClaudeCode, AgentState::Error, "e1"), t0);
    assert_eq!(mgr.next_expiry(), Some(t0 + Duration::from_secs(60)));
    assert!(mgr.active_view(t0 + Duration::from_secs(59)).is_some());
    assert!(mgr.prune_expired(t0 + Duration::from_secs(60)));
    assert!(mgr.active_view(t0 + Duration::from_secs(60)).is_none());

    mgr.apply_event(ev(AgentKind::Codex, AgentState::Waiting, "w1"), t0);
    assert_eq!(mgr.next_expiry(), Some(t0 + Duration::from_secs(120)));
    assert!(mgr.active_view(t0 + Duration::from_secs(119)).is_some());
    assert!(mgr.prune_expired(t0 + Duration::from_secs(120)));
    assert!(mgr.active_view(t0 + Duration::from_secs(120)).is_none());

    // String length truncation on multibyte UTF-8 boundaries.
    let long_id = "会".repeat(100);
    let long_summary = "摘".repeat(200);
    let view = mgr
        .apply_event(
            AgentEvent::new(
                AgentKind::ClaudeCode,
                AgentState::Working,
                Some(long_id),
                Some(long_summary),
            ),
            t0,
        )
        .expect("working active");
    assert!(view.session_id().len() <= MAX_SESSION_ID_BYTES);
    assert!(view.summary().expect("summary").len() <= MAX_SUMMARY_BYTES);

    // Session cap evicts lowest-priority/oldest entries cleanly.
    for i in 0..(MAX_SESSIONS + 20) {
        mgr.apply_event(
            ev(AgentKind::Antigravity, AgentState::Done, &format!("s-{i}")),
            t0 + Duration::from_millis(i as u64),
        );
    }
    assert!(mgr.sessions.len() <= MAX_SESSIONS);
}
