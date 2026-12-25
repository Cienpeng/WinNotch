use super::*;

#[test]
fn commands_and_events_flow_through_bus() {
    let (bus, mut cmd_rx) = EventBus::new();
    let mut event_rx = bus.subscribe();

    bus.send_command(AppCommand::SetAvoidMode(AvoidMode::AlwaysVisible))
        .expect("command send should succeed");
    assert_eq!(
        cmd_rx.try_recv().expect("command should be queued"),
        AppCommand::SetAvoidMode(AvoidMode::AlwaysVisible)
    );

    bus.send_command(AppCommand::SetUiScale(UiScale::from_tenths(13)))
        .expect("scale command send should succeed");
    assert_eq!(
        cmd_rx.try_recv().expect("scale command should be queued"),
        AppCommand::SetUiScale(UiScale::from_tenths(13))
    );

    bus.send_command(AppCommand::SetDarkMode(true))
        .expect("dark mode command send should succeed");
    assert_eq!(
        cmd_rx
            .try_recv()
            .expect("dark mode command should be queued"),
        AppCommand::SetDarkMode(true)
    );

    bus.send_command(AppCommand::SetNotchState(NotchState::MediaPlaying))
        .expect("notch command send should succeed");
    assert_eq!(
        cmd_rx.try_recv().expect("notch command should be queued"),
        AppCommand::SetNotchState(NotchState::MediaPlaying)
    );

    #[cfg(debug_assertions)]
    {
        bus.send_command(AppCommand::SetDebugNotchOverride(Some(
            NotchState::MediaPaused,
        )))
        .expect("debug override command send should succeed");
        assert_eq!(
            cmd_rx.try_recv().expect("debug override should be queued"),
            AppCommand::SetDebugNotchOverride(Some(NotchState::MediaPaused))
        );
    }

    let cfg = AppConfig::new().with_idle_mode(IdleMode::AutoHide);
    bus.publish_event(StateEvent::ConfigChanged(cfg.clone()));
    assert_eq!(
        event_rx.try_recv().expect("event should be received"),
        StateEvent::ConfigChanged(cfg)
    );

    #[cfg(debug_assertions)]
    {
        bus.publish_event(StateEvent::DebugNotchOverrideChanged(Some(
            NotchState::MediaPaused,
        )));
        assert_eq!(
            event_rx
                .try_recv()
                .expect("override event should be received"),
            StateEvent::DebugNotchOverrideChanged(Some(NotchState::MediaPaused))
        );
    }

    bus.publish_event(StateEvent::NotchStateChanged(NotchState::MediaPaused));
    assert_eq!(
        event_rx.try_recv().expect("notch event should be received"),
        StateEvent::NotchStateChanged(NotchState::MediaPaused)
    );

    bus.send_command(AppCommand::NotifyBlackholeIngested {
        ingested_count: 2,
        total_count: 5,
    })
    .expect("blackhole command send should succeed");
    assert_eq!(
        cmd_rx
            .try_recv()
            .expect("blackhole command should be queued"),
        AppCommand::NotifyBlackholeIngested {
            ingested_count: 2,
            total_count: 5,
        }
    );

    bus.publish_event(StateEvent::BlackholeFilesIngested {
        ingested_count: 2,
        total_count: 5,
    });
    assert_eq!(
        event_rx
            .try_recv()
            .expect("blackhole event should be received"),
        StateEvent::BlackholeFilesIngested {
            ingested_count: 2,
            total_count: 5,
        }
    );

    let paths = vec![PathBuf::from("demo.txt")];
    bus.send_command(AppCommand::StartBlackholeDragOut(paths.clone()))
        .expect("drag-out command send should succeed");
    assert_eq!(
        cmd_rx
            .try_recv()
            .expect("drag-out command should be queued"),
        AppCommand::StartBlackholeDragOut(paths)
    );

    bus.send_command(AppCommand::NotifyClipboardChanged)
        .expect("clipboard command send should succeed");
    assert_eq!(
        cmd_rx
            .try_recv()
            .expect("clipboard command should be queued"),
        AppCommand::NotifyClipboardChanged
    );
    bus.publish_event(StateEvent::ClipboardHistoryChanged);
    assert_eq!(
        event_rx
            .try_recv()
            .expect("clipboard event should be received"),
        StateEvent::ClipboardHistoryChanged
    );

    bus.send_command(AppCommand::ToggleLauncher)
        .expect("launcher toggle send should succeed");
    assert_eq!(
        cmd_rx.try_recv().expect("launcher toggle should be queued"),
        AppCommand::ToggleLauncher
    );
    bus.send_command(AppCommand::SetLauncherExpanded(true))
        .expect("launcher expanded send should succeed");
    assert_eq!(
        cmd_rx
            .try_recv()
            .expect("launcher expanded should be queued"),
        AppCommand::SetLauncherExpanded(true)
    );
    bus.publish_event(StateEvent::LauncherVisibilityChanged(true));
    assert_eq!(
        event_rx
            .try_recv()
            .expect("launcher event should be received"),
        StateEvent::LauncherVisibilityChanged(true)
    );
}

#[test]
fn publishing_without_subscribers_does_not_fail() {
    let (bus, _cmd_rx) = EventBus::new();
    bus.publish_event(StateEvent::QuitRequested);
}
