use crate::{PlatformWindowHandle, WinPlatformError};

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{HINSTANCE, LPARAM, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, HICON, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED,
    LoadImageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SendMessageW, WM_SETICON,
};
#[cfg(target_os = "windows")]
use windows::core::PCWSTR;

/// Primary icon resource ordinal compiled into `winnotch.exe` by `crates/app/build.rs`.
pub const APP_ICON_RESOURCE_ID: u16 = 1;

/// Loads an owned small `HICON` handle matching the current system DPI (`SM_CXSMICON`/`SM_CYSMICON`)
/// from embedded resource ID `1`.
///
/// The returned handle uses `LR_DEFAULTCOLOR` so callers (such as `tray_icon::Icon::from_handle`)
/// own it and may safely destroy it with `DestroyIcon`.
pub fn load_tray_icon_handle() -> Result<isize, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hicon = load_resource_icon(APP_ICON_RESOURCE_ID, SM_CXSMICON, SM_CYSMICON, false)?;
        Ok(hicon.0 as isize)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Applies the embedded application icon (`ICON_SMALL` and `ICON_BIG`) to `handle` via `WM_SETICON`
/// so taskbar buttons and `Alt + Tab` switchers render the crisp multi-size `.ico`.
pub fn apply_app_icon_to_hwnd(handle: PlatformWindowHandle) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = crate::hwnd::to_hwnd(handle)?;
        let small = load_resource_icon(APP_ICON_RESOURCE_ID, SM_CXSMICON, SM_CYSMICON, true)?;
        let big = load_resource_icon(APP_ICON_RESOURCE_ID, SM_CXICON, SM_CYICON, true)?;
        unsafe {
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(small.0 as isize)),
            );
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(big.0 as isize)),
            );
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = handle;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
fn load_resource_icon(
    resource_id: u16,
    cx_metric: windows::Win32::UI::WindowsAndMessaging::SYSTEM_METRICS_INDEX,
    cy_metric: windows::Win32::UI::WindowsAndMessaging::SYSTEM_METRICS_INDEX,
    shared: bool,
) -> Result<HICON, WinPlatformError> {
    let hmodule = unsafe { GetModuleHandleW(None) }
        .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
    let hinstance = HINSTANCE(hmodule.0);
    let cx = unsafe { GetSystemMetrics(cx_metric) }.max(16);
    let cy = unsafe { GetSystemMetrics(cy_metric) }.max(16);
    let flags = if shared { LR_SHARED } else { LR_DEFAULTCOLOR };

    let loaded = unsafe {
        LoadImageW(
            Some(hinstance),
            PCWSTR(resource_id as usize as *const u16),
            IMAGE_ICON,
            cx,
            cy,
            flags,
        )
    }
    .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
    if loaded.0.is_null() {
        return Err(WinPlatformError::PlatformCallFailed(format!(
            "LoadImageW returned null for icon resource {resource_id}"
        )));
    }
    Ok(HICON(loaded.0))
}
