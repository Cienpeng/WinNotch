use crate::{PhysicalRect, PlatformWindowHandle, WinPlatformError};

#[cfg(target_os = "windows")]
use crate::hwnd::to_hwnd;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{LPARAM, POINT, RECT};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromPoint, MonitorFromWindow,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, MONITORINFOF_PRIMARY, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOZORDER, SetWindowPos,
};
#[cfg(target_os = "windows")]
use windows::core::BOOL;

#[cfg(target_os = "windows")]
const STANDARD_DPI: f32 = 96.0;

/// Physical bounds, work area, and DPI scale factor for a display monitor.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorInfo {
    pub physical_bounds: PhysicalRect,
    pub work_area: PhysicalRect,
    pub scale_factor: f32,
    pub is_primary: bool,
}

impl MonitorInfo {
    /// Creates a [`MonitorInfo`] snapshot.
    pub fn new(
        physical_bounds: PhysicalRect,
        work_area: PhysicalRect,
        scale_factor: f32,
        is_primary: bool,
    ) -> Self {
        Self {
            physical_bounds,
            work_area,
            scale_factor: scale_factor.max(0.5),
            is_primary,
        }
    }

    /// Converts a logical pixel length into physical screen pixels using `scale_factor`.
    pub fn logical_to_physical(&self, logical: f32) -> i32 {
        (logical * self.scale_factor).round().max(0.0) as i32
    }

    /// Computes a horizontally centered top-docked physical rectangle (`y = monitor_top`).
    pub fn top_center_rect(&self, logical_width: f32, logical_height: f32) -> PhysicalRect {
        self.top_center_rect_with_scale(logical_width, logical_height, self.scale_factor)
    }

    /// Computes a horizontally centered top-docked physical rectangle using an explicit scale factor.
    pub fn top_center_rect_with_scale(
        &self,
        logical_width: f32,
        logical_height: f32,
        scale_factor: f32,
    ) -> PhysicalRect {
        let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            self.scale_factor
        };
        let mut physical_w = (logical_width * scale).round().max(0.0) as i32;
        if self.physical_bounds.width > 0 {
            physical_w = physical_w.min(self.physical_bounds.width);
        }
        let physical_h = (logical_height * scale).round().max(0.0) as i32;
        let x = self.physical_bounds.x + ((self.physical_bounds.width - physical_w) / 2);
        PhysicalRect::new(x, self.physical_bounds.y, physical_w, physical_h)
    }

    /// Computes a right-edge work-area docked physical rectangle centered vertically.
    pub fn right_dock_rect(&self, logical_width: f32, height_ratio: f32) -> PhysicalRect {
        let physical_w = self
            .logical_to_physical(logical_width)
            .min(self.work_area.width)
            .max(1);
        let clamped_ratio = height_ratio.clamp(0.1, 1.0);
        let physical_h = ((self.work_area.height as f32) * clamped_ratio)
            .round()
            .clamp(1.0, self.work_area.height.max(1) as f32) as i32;
        let x = self.work_area.x + self.work_area.width - physical_w;
        let y = self.work_area.y + ((self.work_area.height - physical_h) / 2);
        PhysicalRect::new(x, y, physical_w, physical_h)
    }

    /// Computes a horizontally centered physical rectangle anchored at `top_ratio` of the work area.
    pub fn launcher_center_rect(
        &self,
        logical_width: f32,
        logical_height: f32,
        top_ratio: f32,
    ) -> PhysicalRect {
        let physical_w = self
            .logical_to_physical(logical_width)
            .min(self.work_area.width)
            .max(1);
        let physical_h = self
            .logical_to_physical(logical_height)
            .min(self.work_area.height)
            .max(1);
        let x = self.work_area.x + ((self.work_area.width - physical_w) / 2);
        let ratio = top_ratio.clamp(0.05, 0.45);
        let max_y = self.work_area.y + (self.work_area.height - physical_h).max(0);
        let y =
            (self.work_area.y + ((self.work_area.height as f32) * ratio).round() as i32).min(max_y);
        PhysicalRect::new(x, y, physical_w, physical_h)
    }

    /// Computes the full-width top-edge hotzone strip in physical pixels.
    pub fn top_edge_hotzone(&self, logical_height: f32) -> PhysicalRect {
        let physical_h = self.logical_to_physical(logical_height).max(1);
        PhysicalRect::new(
            self.physical_bounds.x,
            self.physical_bounds.y,
            self.physical_bounds.width,
            physical_h,
        )
    }
}

/// Enumerates all active display monitors with per-monitor DPI scale factors.
pub fn enumerate_monitors() -> Result<Vec<MonitorInfo>, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let mut monitors: Vec<MonitorInfo> = Vec::new();
        let lparam = LPARAM((&raw mut monitors) as isize);
        let ok = unsafe { EnumDisplayMonitors(None, None, Some(enum_monitor_proc), lparam) };
        if !ok.as_bool() {
            return Err(WinPlatformError::PlatformCallFailed(
                "EnumDisplayMonitors failed".to_string(),
            ));
        }
        Ok(monitors)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Returns the primary display monitor without enumerating all attached displays.
pub fn primary_monitor() -> Result<MonitorInfo, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hmon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        read_monitor_info(hmon)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Returns monitor metadata for the display hosting `handle`.
pub fn monitor_for_window(handle: PlatformWindowHandle) -> Result<MonitorInfo, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY) };
        read_monitor_info(hmon)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = handle;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Docks `handle` horizontally centered at the top edge (`y = 0`) of the primary monitor.
pub fn dock_top_center(
    handle: PlatformWindowHandle,
    logical_width: u32,
    logical_height: u32,
) -> Result<MonitorInfo, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        let monitor = primary_monitor()?;
        let rect = monitor.top_center_rect(logical_width as f32, logical_height as f32);
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
            )
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        }
        Ok(monitor)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (handle, logical_width, logical_height);
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Docks `handle` flush against the right edge of the primary monitor work area.
pub fn dock_right_edge(
    handle: PlatformWindowHandle,
    logical_width: f32,
    height_ratio: f32,
) -> Result<MonitorInfo, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        let monitor = primary_monitor()?;
        let rect = monitor.right_dock_rect(logical_width, height_ratio);
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
            )
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        }
        Ok(monitor)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (handle, logical_width, height_ratio);
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Positions `handle` horizontally centered near the upper-middle of the primary monitor work area.
pub fn dock_launcher_center(
    handle: PlatformWindowHandle,
    logical_width: f32,
    logical_height: f32,
    top_ratio: f32,
) -> Result<MonitorInfo, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        let monitor = primary_monitor()?;
        let rect = monitor.launcher_center_rect(logical_width, logical_height, top_ratio);
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
            )
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        }
        Ok(monitor)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (handle, logical_width, logical_height, top_ratio);
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Resizes `launcher_win` in place while keeping its top-left corner and focus untouched.
pub fn resize_launcher_height(
    handle: PlatformWindowHandle,
    logical_width: f32,
    logical_height: f32,
) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        let monitor = monitor_for_window(handle).or_else(|_| primary_monitor())?;
        let physical_w = monitor
            .logical_to_physical(logical_width)
            .min(monitor.work_area.width)
            .max(1);
        let physical_h = monitor
            .logical_to_physical(logical_height)
            .min(monitor.work_area.height)
            .max(1);
        unsafe {
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                physical_w,
                physical_h,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (handle, logical_width, logical_height);
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Centers a normal window within the primary monitor work area without altering its Z-order.
pub fn center_window_on_primary(
    handle: PlatformWindowHandle,
    logical_width: f32,
    logical_height: f32,
) -> Result<MonitorInfo, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        let monitor = primary_monitor()?;
        let physical_w = monitor
            .logical_to_physical(logical_width)
            .min(monitor.work_area.width)
            .max(1);
        let physical_h = monitor
            .logical_to_physical(logical_height)
            .min(monitor.work_area.height)
            .max(1);
        let x = monitor.work_area.x + ((monitor.work_area.width - physical_w) / 2);
        let y = monitor.work_area.y + ((monitor.work_area.height - physical_h) / 2);
        unsafe {
            SetWindowPos(
                hwnd,
                None,
                x,
                y,
                physical_w,
                physical_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        }
        Ok(monitor)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (handle, logical_width, logical_height);
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn enum_monitor_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _lprect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let monitors = unsafe { &mut *(lparam.0 as *mut Vec<MonitorInfo>) };
    if let Ok(info) = read_monitor_info(hmonitor) {
        monitors.push(info);
    }
    BOOL(1)
}

#[cfg(target_os = "windows")]
fn read_monitor_info(hmonitor: HMONITOR) -> Result<MonitorInfo, WinPlatformError> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let ok = unsafe { GetMonitorInfoW(hmonitor, &mut info) };
    if !ok.as_bool() {
        return Err(WinPlatformError::PlatformCallFailed(
            "GetMonitorInfoW failed".to_string(),
        ));
    }
    let mut dpi_x = 96_u32;
    let mut dpi_y = 96_u32;
    let scale_factor =
        if unsafe { GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.is_ok()
        {
            dpi_x as f32 / STANDARD_DPI
        } else {
            1.0
        };
    let bounds = rect_from_win32(info.rcMonitor);
    let work = rect_from_win32(info.rcWork);
    let is_primary = (info.dwFlags & MONITORINFOF_PRIMARY) != 0;
    Ok(MonitorInfo::new(bounds, work, scale_factor, is_primary))
}

#[cfg(target_os = "windows")]
fn rect_from_win32(rect: RECT) -> PhysicalRect {
    PhysicalRect::new(
        rect.left,
        rect.top,
        rect.right.saturating_sub(rect.left),
        rect.bottom.saturating_sub(rect.top),
    )
}

#[cfg(test)]
#[path = "../../../tests/win_platform/monitor_tests.rs"]
mod tests;
