use super::*;

#[test]
fn tray_rgba_matches_expected_dimensions() {
    let rgba = generate_tray_rgba();
    assert_eq!(rgba.len(), (TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4) as usize);
}

#[test]
fn menu_id_mapping_dispatches_expected_commands() {
    let ids = TrayMenuIds {
        avoid_items: vec![
            (AvoidMode::Smart, MenuId::new("a1")),
            (AvoidMode::AlwaysVisible, MenuId::new("a2")),
            (AvoidMode::GhostAvoid, MenuId::new("a3")),
        ],
        idle_items: vec![
            (IdleMode::MinimalNotch, MenuId::new("i1")),
            (IdleMode::AutoHide, MenuId::new("i2")),
            (IdleMode::SystemBar, MenuId::new("i3")),
        ],
        scale_items: vec![
            (UiScale::X090, MenuId::new("s090")),
            (UiScale::X100, MenuId::new("s100")),
            (UiScale::X115, MenuId::new("s115")),
            (UiScale::X130, MenuId::new("s130")),
        ],
        #[cfg(debug_assertions)]
        debug_overrides: vec![
            (None, MenuId::new("d_live")),
            (Some(NotchState::Idle), MenuId::new("d_idle")),
            (Some(NotchState::MediaPlaying), MenuId::new("d_play")),
            (Some(NotchState::MediaPaused), MenuId::new("d_pause")),
            (Some(NotchState::MediaExpanded), MenuId::new("d_exp")),
            (Some(NotchState::Hidden), MenuId::new("d_hide")),
        ],
        toggle_launcher: MenuId::new("ln"),
        toggle_sidebar: MenuId::new("sb"),
        open_settings: MenuId::new("st"),
        quit: MenuId::new("q"),
    };

    assert_eq!(
        ids.command_for(&MenuId::new("a3")),
        Some(AppCommand::SetAvoidMode(AvoidMode::GhostAvoid))
    );
    assert_eq!(
        ids.command_for(&MenuId::new("i2")),
        Some(AppCommand::SetIdleMode(IdleMode::AutoHide))
    );
    assert_eq!(
        ids.command_for(&MenuId::new("s115")),
        Some(AppCommand::SetUiScale(UiScale::X115))
    );
    #[cfg(debug_assertions)]
    {
        assert_eq!(
            ids.command_for(&MenuId::new("d_live")),
            Some(AppCommand::SetDebugNotchOverride(None))
        );
        assert_eq!(
            ids.command_for(&MenuId::new("d_play")),
            Some(AppCommand::SetDebugNotchOverride(Some(
                NotchState::MediaPlaying
            )))
        );
        assert_eq!(
            ids.command_for(&MenuId::new("d_exp")),
            Some(AppCommand::SetDebugNotchOverride(Some(
                NotchState::MediaExpanded
            )))
        );
    }
    assert_eq!(
        ids.command_for(&MenuId::new("ln")),
        Some(AppCommand::ToggleLauncher)
    );
    assert_eq!(
        ids.command_for(&MenuId::new("sb")),
        Some(AppCommand::ToggleSidebar)
    );
    assert_eq!(
        ids.command_for(&MenuId::new("st")),
        Some(AppCommand::OpenSettings)
    );
    assert_eq!(ids.command_for(&MenuId::new("q")), Some(AppCommand::Quit));
    assert_eq!(ids.command_for(&MenuId::new("unknown")), None);
}
