use crate::{WinPlatformError, foreground, hit_test, monitor};

/// Safe opaque wrapper for a native `HWND` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlatformWindowHandle(isize);

impl PlatformWindowHandle {
    /// Wraps a raw platform window handle integer.
    pub fn new(raw: isize) -> Self {
        Self(raw)
    }

    /// Returns the underlying raw integer representation.
    pub fn raw(self) -> isize {
        self.0
    }
}

/// Axis-aligned rectangle measured in physical screen pixels.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PhysicalRect {
    /// Creates a new physical-pixel rectangle.
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Returns `true` when `(px_x, px_y)` lies inside the rectangle bounds.
    pub fn contains(&self, px_x: i32, px_y: i32) -> bool {
        if self.width <= 0 || self.height <= 0 {
            return false;
        }
        px_x >= self.x
            && px_x < self.x.saturating_add(self.width)
            && px_y >= self.y
            && px_y < self.y.saturating_add(self.height)
    }

    /// Expands the left, right, and bottom edges while keeping the top edge anchored.
    pub fn inflate(&self, pad_x: i32, pad_bottom: i32) -> Self {
        let px = pad_x.max(0);
        let pb = pad_bottom.max(0);
        Self {
            x: self.x.saturating_sub(px),
            y: self.y,
            width: self.width.saturating_add(px.saturating_mul(2)),
            height: self.height.saturating_add(pb),
        }
    }

    /// Computes a horizontally centered top-anchored sub-rectangle within `self`.
    pub fn centered_top_subrect(&self, width: i32, height: i32) -> Self {
        let w = width.clamp(0, self.width.max(0));
        let h = height.clamp(0, self.height.max(0));
        let x = self.x + ((self.width - w) / 2);
        Self::new(x, self.y, w, h)
    }
}

/// Safe boundary trait encapsulating Windows-specific window positioning and hit-testing.
pub trait WindowController {
    /// Toggles `WS_EX_TRANSPARENT` click-through behavior on the target window.
    fn set_click_through(
        &self,
        handle: PlatformWindowHandle,
        enabled: bool,
    ) -> Result<(), WinPlatformError>;

    /// Docks the window horizontally centered at the top edge (`y = 0`) of the target monitor.
    fn dock_top_center(
        &self,
        handle: PlatformWindowHandle,
        width: u32,
        height: u32,
    ) -> Result<(), WinPlatformError>;

    /// Returns `true` when a fullscreen exclusive application is active.
    fn is_fullscreen_app_active(&self) -> Result<bool, WinPlatformError>;

    /// Returns `true` when the active foreground window is maximized.
    fn is_foreground_maximized(&self) -> Result<bool, WinPlatformError>;
}

/// Default Win32 implementation of [`WindowController`].
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsController;

impl WindowController for WindowsController {
    fn set_click_through(
        &self,
        handle: PlatformWindowHandle,
        enabled: bool,
    ) -> Result<(), WinPlatformError> {
        hit_test::set_click_through(handle, enabled)
    }

    fn dock_top_center(
        &self,
        handle: PlatformWindowHandle,
        width: u32,
        height: u32,
    ) -> Result<(), WinPlatformError> {
        monitor::dock_top_center(handle, width, height).map(|_| ())
    }

    fn is_fullscreen_app_active(&self) -> Result<bool, WinPlatformError> {
        foreground::is_fullscreen_app_active()
    }

    fn is_foreground_maximized(&self) -> Result<bool, WinPlatformError> {
        foreground::is_foreground_maximized()
    }
}

/// Returns the current local wall-clock `(hour, minute)` in 24-hour format.
pub fn local_clock_hhmm() -> (u8, u8) {
    #[cfg(target_os = "windows")]
    {
        // SAFETY: `GetLocalTime` writes into a stack-allocated `SYSTEMTIME` with no preconditions.
        let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        ((st.wHour % 24) as u8, (st.wMinute % 60) as u8)
    }
    #[cfg(not(target_os = "windows"))]
    {
        (0, 0)
    }
}

#[cfg(test)]
#[path = "../../../tests/win_platform/controller_tests.rs"]
mod tests;
