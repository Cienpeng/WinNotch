use pin_window::PinError;

use crate::PhysicalRect;

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HWND, RECT};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::HiDpi::GetDpiForWindow;
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, HWND_NOTOPMOST, HWND_TOPMOST,
    IsIconic, IsWindow, IsWindowVisible, IsZoomed, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetWindowPos, WS_EX_TOPMOST,
};

#[cfg(target_os = "windows")]
const STANDARD_DPI: f32 = 96.0;

/// Metadata for a validated top-level window eligible to be pinned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TargetWindowMeta {
    pub(crate) hwnd: isize,
    pub(crate) title: String,
    pub(crate) class_name: String,
    pub(crate) process_id: u32,
}

/// Real-time visual geometry and visibility snapshot of a pinned window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowVisualState {
    pub rect: PhysicalRect,
    pub visible: bool,
    pub minimized: bool,
    pub cloaked: bool,
    pub maximized: bool,
    pub dpi_scale: f32,
}

/// Returns `true` for desktop, shell, taskbar, overlay, and core UWP host window classes.
pub(crate) fn is_forbidden_class_name(name: &str) -> bool {
    matches!(
        name,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "ApplicationFrameInputSinkWindow"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "TaskListThumbnailWnd"
            | "XamlExplorerHostIslandWindow"
            | "MultitaskingViewFrame"
            | "ForegroundStaging"
            | "WinNotchPinBorderOverlay"
    )
}

/// Intersects `rect` with `bounds`, returning an empty rect if they do not overlap.
pub(crate) fn clamp_rect_to_bounds(rect: PhysicalRect, bounds: PhysicalRect) -> PhysicalRect {
    let left = rect.x.max(bounds.x);
    let top = rect.y.max(bounds.y);
    let right = (rect.x + rect.width).min(bounds.x + bounds.width);
    let bottom = (rect.y + rect.height).min(bounds.y + bounds.height);
    PhysicalRect::new(left, top, (right - left).max(0), (bottom - top).max(0))
}

/// Resolves and validates the current foreground top-level window for pinning.
pub(crate) fn resolve_active_pinnable_window() -> Result<TargetWindowMeta, PinError> {
    #[cfg(target_os = "windows")]
    {
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() {
            return Err(PinError::NoActiveWindow);
        }
        let ancestor = unsafe { GetAncestor(fg, GA_ROOT) };
        let root = if ancestor.0.is_null() { fg } else { ancestor };
        if root.0.is_null() || !unsafe { IsWindow(Some(root)) }.as_bool() {
            return Err(PinError::NoActiveWindow);
        }

        let mut pid = 0_u32;
        let _ = unsafe { GetWindowThreadProcessId(root, Some(&mut pid)) };
        if pid == std::process::id() {
            return Err(PinError::ForbiddenWindow);
        }

        let class_name = read_class_name(root);
        if is_forbidden_class_name(&class_name) {
            return Err(PinError::ForbiddenWindow);
        }

        let visible = unsafe { IsWindowVisible(root) }.as_bool();
        let minimized = unsafe { IsIconic(root) }.as_bool();
        let cloaked = is_window_cloaked(root);
        if !visible || minimized || cloaked {
            return Err(PinError::WindowNotVisible);
        }

        let raw_title = read_window_title(root);
        let title = if raw_title.trim().is_empty() {
            if class_name.trim().is_empty() {
                "窗口".to_owned()
            } else {
                class_name.clone()
            }
        } else {
            raw_title.trim().to_owned()
        };

        Ok(TargetWindowMeta {
            hwnd: root.0 as isize,
            title,
            class_name,
            process_id: pid,
        })
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(PinError::ServiceUnavailable)
    }
}

/// Applies `HWND_TOPMOST` or `HWND_NOTOPMOST` and maps UIPI rejections to [`PinError::AccessDenied`].
pub(crate) fn set_window_topmost(hwnd_raw: isize, topmost: bool) -> Result<(), PinError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = raw_to_hwnd(hwnd_raw).ok_or(PinError::NoActiveWindow)?;
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return Err(PinError::NoActiveWindow);
        }
        let insert_after = if topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let res = unsafe {
            SetWindowPos(
                hwnd,
                Some(insert_after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
        if let Err(err) = res {
            if err.code() == ERROR_ACCESS_DENIED.to_hresult() {
                return Err(PinError::AccessDenied);
            }
            return Err(PinError::PlatformFailed(err.to_string()));
        }

        // Guard against UIPI silently accepting SetWindowPos without applying WS_EX_TOPMOST.
        if topmost {
            let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 };
            if (ex_style & WS_EX_TOPMOST.0) == 0 {
                return Err(PinError::AccessDenied);
            }
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, topmost);
        Err(PinError::ServiceUnavailable)
    }
}

/// Reads the shadow-stripped visual bounds, visibility flags, and DPI scale of `hwnd_raw`.
pub(crate) fn query_window_visual_state(hwnd_raw: isize) -> Option<WindowVisualState> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = raw_to_hwnd(hwnd_raw)?;
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return None;
        }
        let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
        let minimized = unsafe { IsIconic(hwnd) }.as_bool();
        let cloaked = is_window_cloaked(hwnd);
        let maximized = unsafe { IsZoomed(hwnd) }.as_bool();

        let mut rect = query_extended_frame_rect(hwnd).or_else(|| query_window_rect(hwnd))?;
        if maximized && let Some(work_area) = query_monitor_work_area(hwnd) {
            rect = clamp_rect_to_bounds(rect, work_area);
        }

        let dpi = unsafe { GetDpiForWindow(hwnd) };
        let dpi_scale = if dpi == 0 {
            1.0
        } else {
            (dpi as f32 / STANDARD_DPI).clamp(1.0, 4.0)
        };

        Some(WindowVisualState {
            rect,
            visible,
            minimized,
            cloaked,
            maximized,
            dpi_scale,
        })
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
        None
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn raw_to_hwnd(hwnd_raw: isize) -> Option<HWND> {
    if hwnd_raw == 0 {
        return None;
    }
    Some(HWND(hwnd_raw as *mut core::ffi::c_void))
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
fn query_extended_frame_rect(hwnd: HWND) -> Option<PhysicalRect> {
    let mut rect = RECT::default();
    let ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            size_of::<RECT>() as u32,
        )
    };
    if ok.is_err() {
        return None;
    }
    let width = rect.right.saturating_sub(rect.left);
    let height = rect.bottom.saturating_sub(rect.top);
    if width <= 0 || height <= 0 {
        return None;
    }
    Some(PhysicalRect::new(rect.left, rect.top, width, height))
}

#[cfg(target_os = "windows")]
fn query_window_rect(hwnd: HWND) -> Option<PhysicalRect> {
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return None;
    }
    Some(PhysicalRect::new(
        rect.left,
        rect.top,
        rect.right.saturating_sub(rect.left),
        rect.bottom.saturating_sub(rect.top),
    ))
}

#[cfg(target_os = "windows")]
fn query_monitor_work_area(hwnd: HWND) -> Option<PhysicalRect> {
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(hmon, &mut info) }.as_bool() {
        return None;
    }
    let rc = info.rcWork;
    Some(PhysicalRect::new(
        rc.left,
        rc.top,
        rc.right.saturating_sub(rc.left),
        rc.bottom.saturating_sub(rc.top),
    ))
}

#[cfg(target_os = "windows")]
fn read_class_name(hwnd: HWND) -> String {
    let mut buf = [0_u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

#[cfg(target_os = "windows")]
fn read_window_title(hwnd: HWND) -> String {
    let mut buf = [0_u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

#[cfg(test)]
#[path = "../../../../tests/win_platform/pin_window/win_ops_tests.rs"]
mod tests;
