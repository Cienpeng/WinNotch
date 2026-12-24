use crate::WinPlatformError;

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{HWND, RECT};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, WS_CAPTION, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QunsKind {
    Other,
    Busy,
    ExclusiveOrPresentation,
}

fn resolve_quns_fullscreen(quns: QunsKind, has_active_external_window: bool) -> bool {
    match quns {
        QunsKind::ExclusiveOrPresentation => true,
        QunsKind::Busy => has_active_external_window,
        QunsKind::Other => false,
    }
}

/// Combined foreground window state queried in a single allocation-free pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ForegroundState {
    pub fullscreen: bool,
    pub maximized: bool,
}

/// Queries both fullscreen and maximized foreground status in one pass without heap allocations.
pub fn query_foreground_state() -> Result<ForegroundState, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let quns = match unsafe { SHQueryUserNotificationState() } {
            Ok(QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE) => {
                QunsKind::ExclusiveOrPresentation
            }
            Ok(QUNS_BUSY) => QunsKind::Busy,
            _ => QunsKind::Other,
        };
        let Some(hwnd) = external_foreground_hwnd() else {
            return Ok(ForegroundState {
                fullscreen: resolve_quns_fullscreen(quns, false),
                maximized: false,
            });
        };
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || is_window_cloaked(hwnd) {
                return Ok(ForegroundState {
                    fullscreen: resolve_quns_fullscreen(quns, false),
                    maximized: false,
                });
            }
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if is_non_app_overlay_ex_style(ex_style) {
                return Ok(ForegroundState {
                    fullscreen: resolve_quns_fullscreen(quns, false),
                    maximized: false,
                });
            }
            let maximized = IsZoomed(hwnd).as_bool();
            let mut fullscreen = resolve_quns_fullscreen(quns, true);
            if !fullscreen && !IsIconic(hwnd).as_bool() {
                fullscreen = is_hwnd_borderless_fullscreen(hwnd, maximized);
            }
            Ok(ForegroundState {
                fullscreen,
                maximized,
            })
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Returns `true` when an exclusive or borderless fullscreen application is active.
pub fn is_fullscreen_app_active() -> Result<bool, WinPlatformError> {
    query_foreground_state().map(|s| s.fullscreen)
}

/// Returns `true` when a non-shell external foreground window is maximized.
pub fn is_foreground_maximized() -> Result<bool, WinPlatformError> {
    query_foreground_state().map(|s| s.maximized)
}

#[cfg(target_os = "windows")]
fn external_foreground_hwnd() -> Option<HWND> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid = 0_u32;
    let _ = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == std::process::id() {
        return None;
    }
    let mut buf = [0_u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len > 0 && is_shell_class_utf16(&buf[..len as usize]) {
        return None;
    }
    Some(hwnd)
}

#[cfg(target_os = "windows")]
unsafe fn is_hwnd_borderless_fullscreen(hwnd: HWND, is_zoomed: bool) -> bool {
    let mut win_rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut win_rect) }.is_err() {
        return false;
    }
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(hmon, &mut info) }.as_bool() {
        return false;
    }
    let covers = rect_covers_monitor(
        (win_rect.left, win_rect.top, win_rect.right, win_rect.bottom),
        (
            info.rcMonitor.left,
            info.rcMonitor.top,
            info.rcMonitor.right,
            info.rcMonitor.bottom,
        ),
    );
    if !covers {
        return false;
    }
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
    !is_zoomed || (style & WS_CAPTION.0) == 0
}

#[cfg(target_os = "windows")]
fn is_window_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0_u32;
    let ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
    };
    ok.is_ok() && cloaked != 0
}

#[cfg(target_os = "windows")]
fn is_non_app_overlay_ex_style(ex_style: u32) -> bool {
    is_non_app_overlay_ex_style_bits(ex_style, WS_EX_TOOLWINDOW.0, WS_EX_NOACTIVATE.0)
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn is_non_app_overlay_ex_style_bits(ex_style: u32, toolwindow: u32, noactivate: u32) -> bool {
    (ex_style & (toolwindow | noactivate)) != 0
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn is_shell_class_utf16(name: &[u16]) -> bool {
    const PROGMAN: &[u16] = &[
        b'P' as u16,
        b'r' as u16,
        b'o' as u16,
        b'g' as u16,
        b'm' as u16,
        b'a' as u16,
        b'n' as u16,
    ];
    const WORKER_W: &[u16] = &[
        b'W' as u16,
        b'o' as u16,
        b'r' as u16,
        b'k' as u16,
        b'e' as u16,
        b'r' as u16,
        b'W' as u16,
    ];
    const SHELL_TRAY: &[u16] = &[
        b'S' as u16,
        b'h' as u16,
        b'e' as u16,
        b'l' as u16,
        b'l' as u16,
        b'_' as u16,
        b'T' as u16,
        b'r' as u16,
        b'a' as u16,
        b'y' as u16,
        b'W' as u16,
        b'n' as u16,
        b'd' as u16,
    ];
    const SHELL_SEC_TRAY: &[u16] = &[
        b'S' as u16,
        b'h' as u16,
        b'e' as u16,
        b'l' as u16,
        b'l' as u16,
        b'_' as u16,
        b'S' as u16,
        b'e' as u16,
        b'c' as u16,
        b'o' as u16,
        b'n' as u16,
        b'd' as u16,
        b'a' as u16,
        b'r' as u16,
        b'y' as u16,
        b'T' as u16,
        b'r' as u16,
        b'a' as u16,
        b'y' as u16,
        b'W' as u16,
        b'n' as u16,
        b'd' as u16,
    ];
    const FOREGROUND_STAGING: &[u16] = &[
        b'F' as u16,
        b'o' as u16,
        b'r' as u16,
        b'e' as u16,
        b'g' as u16,
        b'r' as u16,
        b'o' as u16,
        b'u' as u16,
        b'n' as u16,
        b'd' as u16,
        b'S' as u16,
        b't' as u16,
        b'a' as u16,
        b'g' as u16,
        b'i' as u16,
        b'n' as u16,
        b'g' as u16,
    ];
    const MULTITASKING_VIEW: &[u16] = &[
        b'M' as u16,
        b'u' as u16,
        b'l' as u16,
        b't' as u16,
        b'i' as u16,
        b't' as u16,
        b'a' as u16,
        b's' as u16,
        b'k' as u16,
        b'i' as u16,
        b'n' as u16,
        b'g' as u16,
        b'V' as u16,
        b'i' as u16,
        b'e' as u16,
        b'w' as u16,
        b'F' as u16,
        b'r' as u16,
        b'a' as u16,
        b'm' as u16,
        b'e' as u16,
    ];
    const XAML_EXPLORER_ISLAND: &[u16] = &[
        b'X' as u16,
        b'a' as u16,
        b'm' as u16,
        b'l' as u16,
        b'E' as u16,
        b'x' as u16,
        b'p' as u16,
        b'l' as u16,
        b'o' as u16,
        b'r' as u16,
        b'e' as u16,
        b'r' as u16,
        b'H' as u16,
        b'o' as u16,
        b's' as u16,
        b't' as u16,
        b'I' as u16,
        b's' as u16,
        b'l' as u16,
        b'a' as u16,
        b'n' as u16,
        b'd' as u16,
        b'W' as u16,
        b'i' as u16,
        b'n' as u16,
        b'd' as u16,
        b'o' as u16,
        b'w' as u16,
    ];
    name == PROGMAN
        || name == WORKER_W
        || name == SHELL_TRAY
        || name == SHELL_SEC_TRAY
        || name == FOREGROUND_STAGING
        || name == MULTITASKING_VIEW
        || name == XAML_EXPLORER_ISLAND
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn rect_covers_monitor(win: (i32, i32, i32, i32), monitor: (i32, i32, i32, i32)) -> bool {
    win.0 <= monitor.0 && win.1 <= monitor.1 && win.2 >= monitor.2 && win.3 >= monitor.3
}

#[cfg(test)]
#[path = "../../../tests/win_platform/foreground_tests.rs"]
mod tests;
