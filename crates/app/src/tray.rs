use anyhow::{Context as _, Result};
use core_state::{AppCommand, EventBus};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const TRAY_ICON_SIZE: u32 = 32;

/// Owns the Windows system tray icon and forwards click events to the custom GPUI tray popup menu.
pub(crate) struct TrayController {
    _tray_icon: TrayIcon,
}

impl TrayController {
    /// Creates the system tray icon without attaching a legacy Win32 menu, routing clicks to
    /// `tray_menu_win` via [`EventBus`].
    ///
    /// Must be called on the main UI thread where the Windows message loop runs.
    pub(crate) fn new(event_bus: EventBus) -> Result<Self> {
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let Some(cmd) = command_for_tray_event(&event)
                && let Err(err) = event_bus.send_command(cmd)
            {
                tracing::warn!(?err, "failed to dispatch tray click command");
            }
        }));

        let icon = build_tray_icon()?;
        let tray_icon = TrayIconBuilder::new()
            .with_tooltip("WinNotch")
            .with_icon(icon)
            .with_menu_on_left_click(false)
            .build()
            .context("failed to create system tray icon")?;

        Ok(Self {
            _tray_icon: tray_icon,
        })
    }
}

impl Drop for TrayController {
    fn drop(&mut self) {
        // Release the cloned `EventBus` held inside `tray_icon`'s global static callback.
        TrayIconEvent::set_event_handler(None::<fn(TrayIconEvent)>);
    }
}

fn command_for_tray_event(event: &TrayIconEvent) -> Option<AppCommand> {
    match event {
        TrayIconEvent::Click {
            position,
            button: MouseButton::Right,
            button_state: MouseButtonState::Up,
            ..
        } => Some(AppCommand::ShowTrayMenu {
            x: position.x.round() as i32,
            y: position.y.round() as i32,
            from_left_click: false,
        }),
        TrayIconEvent::Click {
            position,
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } => Some(AppCommand::ShowTrayMenu {
            x: position.x.round() as i32,
            y: position.y.round() as i32,
            from_left_click: true,
        }),
        _ => None,
    }
}

fn generate_tray_rgba() -> Vec<u8> {
    let size = TRAY_ICON_SIZE as usize;
    let mut rgba = vec![0_u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let idx = (y * size + x) * 4;
            let in_pill = (4..28).contains(&x) && (8..24).contains(&y);
            let on_border = in_pill && (x == 4 || x == 27 || y == 8 || y == 23);
            let in_notch_dot = (13..19).contains(&x) && (14..18).contains(&y);
            if on_border || in_notch_dot {
                rgba[idx..idx + 4].copy_from_slice(&[240, 244, 248, 255]);
            } else if in_pill {
                rgba[idx..idx + 4].copy_from_slice(&[18, 20, 24, 255]);
            }
        }
    }
    rgba
}

fn build_tray_icon() -> Result<Icon> {
    #[cfg(target_os = "windows")]
    match win_platform::load_tray_icon_handle() {
        Ok(hicon) => return Ok(Icon::from_handle(hicon)),
        Err(err) => {
            tracing::warn!(
                ?err,
                "failed to load embedded tray icon resource; falling back to generated RGBA"
            );
        }
    }
    let rgba = generate_tray_rgba();
    Icon::from_rgba(rgba, TRAY_ICON_SIZE, TRAY_ICON_SIZE).context("failed to build RGBA tray icon")
}

#[cfg(test)]
#[path = "../../../tests/app/tray_tests.rs"]
mod tests;
