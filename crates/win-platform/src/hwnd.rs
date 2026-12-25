use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::{PlatformWindowHandle, WinPlatformError};

#[cfg(target_os = "windows")]
use crate::backdrop::{SidebarBackdrop, apply_sidebar_backdrop_hwnd};

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dwm::{
    DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Controls::MARGINS;
#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GWL_EXSTYLE, GWL_STYLE, GetForegroundWindow, GetWindowLongPtrW,
    GetWindowThreadProcessId, HWND_TOPMOST, IsIconic, MA_NOACTIVATE, SW_HIDE, SW_RESTORE, SW_SHOW,
    SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCDESTROY, WS_BORDER, WS_CAPTION, WS_DLGFRAME,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

#[cfg(target_os = "windows")]
const NO_ACTIVATE_SUBCLASS_ID: usize = 0x574E_4E41;

/// Safely extracts a [`PlatformWindowHandle`] from any `HasWindowHandle` window.
pub fn handle_from_window<W: HasWindowHandle>(
    window: &W,
) -> Result<PlatformWindowHandle, WinPlatformError> {
    let raw = window
        .window_handle()
        .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
    match raw.as_raw() {
        RawWindowHandle::Win32(win32) => Ok(PlatformWindowHandle::new(win32.hwnd.get())),
        _ => Err(WinPlatformError::UnsupportedPlatform),
    }
}

/// Injects `TOPMOST | TOOLWINDOW | NOACTIVATE`, removes native borders/DWM shadows,
/// and installs the `WM_MOUSEACTIVATE -> MA_NOACTIVATE` subclass for `notch_win`.
pub fn configure_notch_window(handle: PlatformWindowHandle) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        apply_floating_ex_style(hwnd, true);
        strip_native_chrome(hwnd);
        disable_dwm_border_and_shadow(hwnd);
        install_no_activate_subclass(hwnd)?;
        apply_topmost_frame(hwnd)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = handle;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Configures `sidebar_win` (`TOPMOST | TOOLWINDOW`, no taskbar/Alt+Tab, `Esc`-focusable, Acrylic glass).
pub fn configure_sidebar_window(
    handle: PlatformWindowHandle,
    is_dark: bool,
) -> Result<(), WinPlatformError> {
    configure_floating_acrylic_window(handle, is_dark)
}

/// Updates the DWM dark/light backdrop mode on an existing `sidebar_win` HWND.
pub fn apply_sidebar_window_theme(
    handle: PlatformWindowHandle,
    is_dark: bool,
) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        apply_dwm_dark_mode_hwnd(hwnd, is_dark);
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (handle, is_dark);
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(any(target_os = "windows", test))]
const SETTINGS_BORDER_COLORREF: u32 = rgb_to_colorref(0xD6, 0xDC, 0xE5);
#[cfg(any(target_os = "windows", test))]
const SETTINGS_DARK_BORDER_COLORREF: u32 = rgb_to_colorref(0x36, 0x3A, 0x44);

#[cfg(any(target_os = "windows", test))]
const fn rgb_to_colorref(r: u8, g: u8, b: u8) -> u32 {
    (b as u32) << 16 | (g as u32) << 8 | r as u32
}

/// Applies Win11 rounded corners, a soft 1px border, and theme-matched DWM chrome to
/// `settings_win` while keeping `WS_CAPTION` intact so `WM_NCCALCSIZE` and `HTCAPTION` drag work.
pub fn configure_settings_window(
    handle: PlatformWindowHandle,
    is_dark: bool,
) -> Result<(), WinPlatformError> {
    apply_settings_window_theme(handle, is_dark)
}

/// Updates Win11 DWM immersive dark mode, rounded corners, and border tint on `settings_win`.
pub fn apply_settings_window_theme(
    handle: PlatformWindowHandle,
    is_dark: bool,
) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        unsafe {
            apply_dwm_dark_mode_hwnd(hwnd, is_dark);
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corner).cast(),
                size_of_val(&corner) as u32,
            );
            let border_color = if is_dark {
                SETTINGS_DARK_BORDER_COLORREF
            } else {
                SETTINGS_BORDER_COLORREF
            };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                (&raw const border_color).cast(),
                size_of_val(&border_color) as u32,
            );
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (handle, is_dark);
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
fn apply_dwm_dark_mode_hwnd(hwnd: HWND, is_dark: bool) {
    unsafe {
        let use_dark: i32 = i32::from(is_dark);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const use_dark).cast(),
            size_of_val(&use_dark) as u32,
        );
    }
}

fn configure_floating_acrylic_window(
    handle: PlatformWindowHandle,
    is_dark: bool,
) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        apply_floating_ex_style(hwnd, false);
        strip_native_chrome(hwnd);
        apply_dwm_dark_mode_hwnd(hwnd, is_dark);
        apply_sidebar_backdrop_hwnd(hwnd, SidebarBackdrop::Acrylic);
        apply_topmost_frame(hwnd)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (handle, is_dark);
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Shows `handle` topmost and actively acquires foreground keyboard focus using `AttachThreadInput`.
pub fn show_and_focus_window(handle: PlatformWindowHandle) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            )
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;

            attach_and_focus_hwnd(hwnd);
            // Re-assert topmost placement so launcher_win always floats above pinned windows.
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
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

/// Restores (if minimized), shows, and focuses a regular window without forcing `WS_EX_TOPMOST`.
pub fn focus_normal_window(handle: PlatformWindowHandle) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        unsafe {
            let show_cmd = if IsIconic(hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            let _ = ShowWindow(hwnd, show_cmd);
            attach_and_focus_hwnd(hwnd);
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = handle;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Toggles `WS_EX_NOACTIVATE` on a window (used when an input explicitly requests focus).
pub fn set_no_activate(
    handle: PlatformWindowHandle,
    no_activate: bool,
) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        apply_floating_ex_style(hwnd, no_activate);
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (handle, no_activate);
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Shows or hides a window without activating or stealing foreground focus.
pub fn set_window_visible(
    handle: PlatformWindowHandle,
    visible: bool,
) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        unsafe {
            if visible {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
                .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
            } else {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (handle, visible);
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn to_hwnd(handle: PlatformWindowHandle) -> Result<HWND, WinPlatformError> {
    if handle.raw() == 0 {
        return Err(WinPlatformError::InvalidWindowHandle);
    }
    Ok(HWND(handle.raw() as *mut core::ffi::c_void))
}

#[cfg(target_os = "windows")]
fn apply_floating_ex_style(hwnd: HWND, no_activate: bool) {
    unsafe {
        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        ex &= !WS_EX_APPWINDOW.0;
        ex |= WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0;
        if no_activate {
            ex |= WS_EX_NOACTIVATE.0;
        } else {
            ex &= !WS_EX_NOACTIVATE.0;
        }
        let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn strip_native_chrome(hwnd: HWND) {
    unsafe {
        let mut style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        style &= !(WS_CAPTION.0 | WS_THICKFRAME.0 | WS_BORDER.0 | WS_DLGFRAME.0 | WS_SYSMENU.0);
        style |= WS_POPUP.0;
        let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);
    }
}

#[cfg(target_os = "windows")]
fn disable_dwm_border_and_shadow(hwnd: HWND) {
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
        } else {
            let policy = DWMNCRP_DISABLED;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY,
                (&raw const policy).cast(),
                size_of_val(&policy) as u32,
            );
        }
        let border_color = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&raw const border_color).cast(),
            size_of_val(&border_color) as u32,
        );
        let corner = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner).cast(),
            size_of_val(&corner) as u32,
        );
    }
}

#[cfg(target_os = "windows")]
unsafe fn attach_and_focus_hwnd(hwnd: HWND) {
    let fg = unsafe { GetForegroundWindow() };
    let current_tid = unsafe { GetCurrentThreadId() };
    let fg_tid = if !fg.0.is_null() {
        unsafe { GetWindowThreadProcessId(fg, None) }
    } else {
        0
    };
    let attached = fg_tid != 0
        && fg_tid != current_tid
        && unsafe { AttachThreadInput(fg_tid, current_tid, true) }.as_bool();
    let _ = unsafe { BringWindowToTop(hwnd) };
    let _ = unsafe { SetForegroundWindow(hwnd) };
    let _ = unsafe { SetFocus(Some(hwnd)) };
    if attached {
        let _ = unsafe { AttachThreadInput(fg_tid, current_tid, false) };
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn apply_topmost_frame(hwnd: HWND) -> Result<(), WinPlatformError> {
    unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
        .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))
    }
}

#[cfg(target_os = "windows")]
fn install_no_activate_subclass(hwnd: HWND) -> Result<(), WinPlatformError> {
    let ok = unsafe {
        SetWindowSubclass(
            hwnd,
            Some(no_activate_subclass_proc),
            NO_ACTIVATE_SUBCLASS_ID,
            0,
        )
    };
    if !ok.as_bool() {
        return Err(WinPlatformError::PlatformCallFailed(
            "SetWindowSubclass failed".to_string(),
        ));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn no_activate_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    uid_subclass: usize,
    _dw_ref_data: usize,
) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_MOUSEACTIVATE {
        let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 };
        if (ex_style & WS_EX_NOACTIVATE.0) != 0 {
            return LRESULT(MA_NOACTIVATE as isize);
        }
    } else if msg == WM_NCDESTROY {
        let _ =
            unsafe { RemoveWindowSubclass(hwnd, Some(no_activate_subclass_proc), uid_subclass) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
#[path = "../../../tests/win_platform/hwnd_tests.rs"]
mod tests;
