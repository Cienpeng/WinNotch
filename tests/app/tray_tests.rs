use super::*;
use tray_icon::dpi::{PhysicalPosition, PhysicalSize};
use tray_icon::{Rect, TrayIconId};

#[test]
fn tray_rgba_matches_expected_dimensions() {
    let rgba = generate_tray_rgba();
    assert_eq!(rgba.len(), (TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4) as usize);
}

#[test]
fn tray_click_events_map_to_custom_popup_commands() {
    let rect = Rect {
        position: PhysicalPosition::new(1800.0, 1040.0),
        size: PhysicalSize::new(24, 24),
    };
    let right_up = TrayIconEvent::Click {
        id: TrayIconId::new("winnotch"),
        position: PhysicalPosition::new(1812.4, 1051.6),
        rect,
        button: MouseButton::Right,
        button_state: MouseButtonState::Up,
    };
    assert_eq!(
        command_for_tray_event(&right_up),
        Some(AppCommand::ShowTrayMenu {
            x: 1812,
            y: 1052,
            from_left_click: false,
        })
    );

    let left_up = TrayIconEvent::Click {
        id: TrayIconId::new("winnotch"),
        position: PhysicalPosition::new(1810.0, 1050.0),
        rect,
        button: MouseButton::Left,
        button_state: MouseButtonState::Up,
    };
    assert_eq!(
        command_for_tray_event(&left_up),
        Some(AppCommand::ShowTrayMenu {
            x: 1810,
            y: 1050,
            from_left_click: true,
        })
    );

    let right_down = TrayIconEvent::Click {
        id: TrayIconId::new("winnotch"),
        position: PhysicalPosition::new(1810.0, 1050.0),
        rect,
        button: MouseButton::Right,
        button_state: MouseButtonState::Down,
    };
    assert_eq!(command_for_tray_event(&right_down), None);
}
