use crate::WinPlatformError;

#[cfg(target_os = "windows")]
use crate::PlatformWindowHandle;
#[cfg(target_os = "windows")]
use crate::hwnd::to_hwnd;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::HWND;
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMSBT_TRANSIENTWINDOW, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Controls::MARGINS;
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_NOREDIRECTIONBITMAP,
};

/// Native DWM translucent glass surface material supported by `sidebar_win`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarBackdrop {
    Acrylic,
    Mica,
}

/// Applies native Windows Acrylic / Mica backdrop, rounded corners, and borderless DWM framing.
pub fn apply_sidebar_backdrop(
    handle: crate::PlatformWindowHandle,
    backdrop: SidebarBackdrop,
) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        apply_sidebar_backdrop_hwnd(hwnd, backdrop);
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (handle, backdrop);
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn apply_sidebar_backdrop_hwnd(hwnd: HWND, backdrop: SidebarBackdrop) {
    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_NOREDIRECTIONBITMAP.0) == 0 {
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        }

        let border_color = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&raw const border_color).cast(),
            size_of_val(&border_color) as u32,
        );

        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner).cast(),
            size_of_val(&corner) as u32,
        );

        let material = match backdrop {
            SidebarBackdrop::Acrylic => DWMSBT_TRANSIENTWINDOW,
            SidebarBackdrop::Mica => DWMSBT_MAINWINDOW,
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const material).cast(),
            size_of_val(&material) as u32,
        );
    }
}

#[cfg(target_os = "windows")]
#[allow(dead_code)]
fn _keep_handle_type_used(_: PlatformWindowHandle) {}
