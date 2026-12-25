use crate::{PlatformWindowHandle, WinPlatformError};

use crate::PhysicalRect;
#[cfg(target_os = "windows")]
use crate::hwnd::to_hwnd;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{COLORREF, POINT, RECT};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_MENU, VK_RBUTTON,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, LWA_ALPHA,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, WS_EX_LAYERED,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TRANSPARENT,
};

const EX_STYLE_TRANSPARENT: u32 = 0x0000_0020;
const EX_STYLE_LAYERED: u32 = 0x0008_0000;
const EX_STYLE_NOREDIRECTIONBITMAP: u32 = 0x0020_0000;

/// Physical pixel height of the top-edge centered drag-wake hotzone.
pub const DRAG_WAKE_HOTZONE_PHYSICAL_PX: i32 = 8;

/// Computes the horizontally centered top-edge `8px` physical drag-wake hotzone.
pub fn centered_top_drag_hotzone(monitor_bounds: PhysicalRect, width_px: i32) -> PhysicalRect {
    let w = width_px.clamp(0, monitor_bounds.width.max(0));
    let x = monitor_bounds.x + ((monitor_bounds.width - w) / 2);
    PhysicalRect::new(x, monitor_bounds.y, w, DRAG_WAKE_HOTZONE_PHYSICAL_PX)
}

/// Pointer coordinates measured in physical screen pixels.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalPoint {
    pub x: i32,
    pub y: i32,
}

impl PhysicalPoint {
    /// Creates a new physical-pixel point.
    pub fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// Low-overhead snapshot of global cursor position and modifier/button state.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointerSnapshot {
    pub cursor: PhysicalPoint,
    pub alt_pressed: bool,
    pub left_button_down: bool,
}

impl PointerSnapshot {
    /// Creates a pointer snapshot from physical coordinates and key/button flags.
    pub fn new(cursor: PhysicalPoint, alt_pressed: bool, left_button_down: bool) -> Self {
        Self {
            cursor,
            alt_pressed,
            left_button_down,
        }
    }
}

fn compute_click_through_ex_style(current: u32, enabled: bool) -> u32 {
    if enabled {
        current | EX_STYLE_LAYERED | EX_STYLE_TRANSPARENT
    } else {
        current & !EX_STYLE_TRANSPARENT
    }
}

fn needs_layered_alpha_init(current: u32, enabled: bool) -> bool {
    enabled && (current & EX_STYLE_LAYERED) == 0 && (current & EX_STYLE_NOREDIRECTIONBITMAP) == 0
}

/// Enables or disables cross-process `WS_EX_LAYERED | WS_EX_TRANSPARENT` click-through.
pub fn set_click_through(
    handle: PlatformWindowHandle,
    enabled: bool,
) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        unsafe {
            let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let next = compute_click_through_ex_style(current, enabled);
            if next == current {
                return Ok(());
            }
            let init_alpha = needs_layered_alpha_init(current, enabled);
            debug_assert_eq!(EX_STYLE_TRANSPARENT, WS_EX_TRANSPARENT.0);
            debug_assert_eq!(EX_STYLE_LAYERED, WS_EX_LAYERED.0);
            debug_assert_eq!(EX_STYLE_NOREDIRECTIONBITMAP, WS_EX_NOREDIRECTIONBITMAP.0);
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
            if init_alpha {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)
                    .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
            }
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (handle, enabled);
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Reads the current `GWL_EXSTYLE` bitmask of the target window.
pub fn window_ex_style(handle: PlatformWindowHandle) -> Result<u32, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        Ok(unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 })
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = handle;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Queries the current physical screen bounding rectangle of the target window.
pub fn window_physical_rect(
    handle: PlatformWindowHandle,
) -> Result<PhysicalRect, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        let mut rect = RECT::default();
        unsafe {
            GetWindowRect(hwnd, &mut rect)
                .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        }
        Ok(PhysicalRect::new(
            rect.left,
            rect.top,
            rect.right.saturating_sub(rect.left),
            rect.bottom.saturating_sub(rect.top),
        ))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = handle;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Samples the global cursor position, `Alt` key, and left mouse button state.
pub fn query_pointer_snapshot() -> Result<PointerSnapshot, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let mut pt = POINT::default();
        unsafe {
            GetCursorPos(&mut pt)
                .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        }
        let alt_pressed = unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) } < 0;
        let left_button_down = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) } < 0;
        Ok(PointerSnapshot::new(
            PhysicalPoint::new(pt.x, pt.y),
            alt_pressed,
            left_button_down,
        ))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Lightweight snapshot used to detect outside clicks or foreground loss on floating popups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PopupDismissSnapshot {
    is_foreground: bool,
    any_mouse_button_down: bool,
    cursor_inside_window: bool,
}

impl PopupDismissSnapshot {
    /// Creates a popup-dismiss snapshot from foreground, button, and hit-test flags.
    pub const fn new(
        is_foreground: bool,
        any_mouse_button_down: bool,
        cursor_inside_window: bool,
    ) -> Self {
        Self {
            is_foreground,
            any_mouse_button_down,
            cursor_inside_window,
        }
    }

    /// Returns `true` when the popup HWND is currently the Win32 foreground window.
    pub const fn is_foreground(self) -> bool {
        self.is_foreground
    }

    /// Returns `true` when left, right, or middle mouse button is currently pressed.
    pub const fn any_mouse_button_down(self) -> bool {
        self.any_mouse_button_down
    }

    /// Returns `true` when the global cursor lies inside the popup's physical bounds.
    pub const fn cursor_inside_window(self) -> bool {
        self.cursor_inside_window
    }
}

/// Stateful edge detector for dismissing a floating popup on outside clicks or focus loss.
#[derive(Debug, Default, Clone, Copy)]
pub struct PopupDismissTracker {
    initialized: bool,
    was_foreground: bool,
    prev_mouse_down: bool,
}

impl PopupDismissTracker {
    /// Creates a fresh tracker for a newly shown popup window.
    pub const fn new() -> Self {
        Self {
            initialized: false,
            was_foreground: false,
            prev_mouse_down: false,
        }
    }

    /// Advances the tracker with the latest snapshot and returns `true` when the popup should hide.
    pub fn should_dismiss(
        &mut self,
        snapshot: PopupDismissSnapshot,
        allow_foreground_loss: bool,
    ) -> bool {
        if !self.initialized {
            self.initialized = true;
            self.prev_mouse_down = snapshot.any_mouse_button_down;
            if allow_foreground_loss && snapshot.is_foreground {
                self.was_foreground = true;
            }
            return false;
        }

        let outside_click_edge = snapshot.any_mouse_button_down
            && !self.prev_mouse_down
            && !snapshot.cursor_inside_window;
        self.prev_mouse_down = snapshot.any_mouse_button_down;

        if outside_click_edge {
            return true;
        }

        if allow_foreground_loss {
            if snapshot.is_foreground {
                self.was_foreground = true;
            } else if self.was_foreground {
                return true;
            }
        }

        false
    }
}

/// Samples foreground ownership, mouse button state, and whether the cursor lies inside `handle`.
pub fn query_popup_dismiss_snapshot(
    handle: PlatformWindowHandle,
) -> Result<PopupDismissSnapshot, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        let is_foreground = unsafe { GetForegroundWindow() } == hwnd;
        let any_mouse_button_down = unsafe {
            GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0
                || GetAsyncKeyState(i32::from(VK_RBUTTON.0)) < 0
                || GetAsyncKeyState(i32::from(VK_MBUTTON.0)) < 0
        };
        let rect = window_physical_rect(handle)?;
        let mut pt = POINT::default();
        unsafe {
            GetCursorPos(&mut pt)
                .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        }
        let cursor_inside_window = rect.contains(pt.x, pt.y);
        Ok(PopupDismissSnapshot::new(
            is_foreground,
            any_mouse_button_down,
            cursor_inside_window,
        ))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = handle;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(test)]
#[path = "../../../tests/win_platform/hit_test_tests.rs"]
mod tests;
