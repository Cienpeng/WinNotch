#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dwm::{
    DWMNCRP_DISABLED, DWMSBT_NONE, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DwmSetWindowAttribute,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, HTCAPTION, HWND_TOPMOST, LWA_ALPHA, PostMessageW,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, WM_NCLBUTTONDOWN, WS_BORDER, WS_CAPTION, WS_DLGFRAME,
    WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};
#[cfg(target_os = "windows")]
use windows::core::{s, w};

/// Minimum allowed opacity for floating sticker windows.
pub const STICKER_MIN_OPACITY: f32 = 0.2;
/// Maximum allowed opacity for floating sticker windows.
pub const STICKER_MAX_OPACITY: f32 = 1.0;

/// Clamps an opacity value to the safe floating sticker range (`0.2..=1.0`).
pub fn clamp_sticker_opacity(opacity: f32) -> f32 {
    if opacity.is_finite() {
        opacity.clamp(STICKER_MIN_OPACITY, STICKER_MAX_OPACITY)
    } else {
        STICKER_MAX_OPACITY
    }
}

/// Converts a clamped floating-point opacity (`0.2..=1.0`) into a Win32 `bAlpha` byte (`51..=255`).
pub fn opacity_to_alpha(opacity: f32) -> u8 {
    let clamped = clamp_sticker_opacity(opacity);
    (clamped * 255.0).round().clamp(51.0, 255.0) as u8
}

/// Configures a floating sticker window as borderless, topmost, hidden from taskbar/`Alt+Tab`,
/// layered, shadowless, and initialized at full opacity (`1.0`).
pub fn configure_sticker_window(hwnd: isize) {
    #[cfg(target_os = "windows")]
    {
        if hwnd == 0 {
            return;
        }
        let hwnd_raw = HWND(hwnd as *mut core::ffi::c_void);
        unsafe {
            let mut style = GetWindowLongPtrW(hwnd_raw, GWL_STYLE) as u32;
            style &= !(WS_CAPTION.0 | WS_THICKFRAME.0 | WS_BORDER.0 | WS_DLGFRAME.0 | WS_SYSMENU.0);
            style |= WS_POPUP.0;
            let _ = SetWindowLongPtrW(hwnd_raw, GWL_STYLE, style as isize);

            let mut ex = GetWindowLongPtrW(hwnd_raw, GWL_EXSTYLE) as u32;
            ex &= !WS_EX_APPWINDOW.0;
            ex |= WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0 | WS_EX_LAYERED.0;
            let _ = SetWindowLongPtrW(hwnd_raw, GWL_EXSTYLE, ex as isize);

            // Disable DWM borders, corners, system backdrop, and Win11 transparent accent box.
            let policy = DWMNCRP_DISABLED;
            let _ = DwmSetWindowAttribute(
                hwnd_raw,
                DWMWA_NCRENDERING_POLICY,
                (&raw const policy).cast(),
                size_of_val(&policy) as u32,
            );
            let corner = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                hwnd_raw,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corner).cast(),
                size_of_val(&corner) as u32,
            );
            let border_color = DWMWA_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd_raw,
                DWMWA_BORDER_COLOR,
                (&raw const border_color).cast(),
                size_of_val(&border_color) as u32,
            );
            let backdrop = DWMSBT_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd_raw,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&raw const backdrop).cast(),
                size_of_val(&backdrop) as u32,
            );
            clear_accent_policy(hwnd_raw);

            let _ = SetWindowPos(
                hwnd_raw,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        set_window_opacity(hwnd, STICKER_MAX_OPACITY);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd;
    }
}

/// Applies system-level window opacity clamped to `0.2..=1.0` via `SetLayeredWindowAttributes`.
pub fn set_window_opacity(hwnd: isize, opacity: f32) {
    #[cfg(target_os = "windows")]
    {
        if hwnd == 0 {
            return;
        }
        let hwnd_raw = HWND(hwnd as *mut core::ffi::c_void);
        let alpha = opacity_to_alpha(opacity);
        unsafe {
            let ex = GetWindowLongPtrW(hwnd_raw, GWL_EXSTYLE) as u32;
            if (ex & WS_EX_LAYERED.0) == 0 {
                let _ = SetWindowLongPtrW(hwnd_raw, GWL_EXSTYLE, (ex | WS_EX_LAYERED.0) as isize);
            }
            let _ = SetLayeredWindowAttributes(hwnd_raw, COLORREF(0), alpha, LWA_ALPHA);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd, opacity);
    }
}

/// Returns `true` when `hwnd` uses DirectComposition (`WS_EX_NOREDIRECTIONBITMAP`), where
/// `SetLayeredWindowAttributes` does not modulate DXGI swapchain alpha.
pub fn is_direct_composition_window(hwnd: isize) -> bool {
    #[cfg(target_os = "windows")]
    {
        if hwnd == 0 {
            return false;
        }
        let hwnd_raw = HWND(hwnd as *mut core::ffi::c_void);
        let ex = unsafe { GetWindowLongPtrW(hwnd_raw, GWL_EXSTYLE) as u32 };
        (ex & WS_EX_NOREDIRECTIONBITMAP.0) != 0
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd;
        false
    }
}

/// Initiates native borderless dragging via `ReleaseCapture` + `WM_NCLBUTTONDOWN(HTCAPTION)`.
pub fn start_window_drag(hwnd: isize) {
    #[cfg(target_os = "windows")]
    {
        if hwnd == 0 {
            return;
        }
        let hwnd_raw = HWND(hwnd as *mut core::ffi::c_void);
        unsafe {
            let _ = ReleaseCapture();
            let _ = PostMessageW(
                Some(hwnd_raw),
                WM_NCLBUTTONDOWN,
                WPARAM(HTCAPTION as usize),
                LPARAM(0),
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd;
    }
}

#[cfg(target_os = "windows")]
fn clear_accent_policy(hwnd: HWND) {
    const WCA_ACCENT_POLICY: i32 = 19;
    const ACCENT_DISABLED: i32 = 0;

    #[repr(C)]
    struct AccentPolicy {
        accent_state: i32,
        accent_flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }
    #[repr(C)]
    struct WindowCompositionAttribData {
        attrib: i32,
        pv_data: *mut core::ffi::c_void,
        cb_data: usize,
    }

    static SET_WCA: std::sync::OnceLock<
        Option<
            unsafe extern "system" fn(
                HWND,
                *mut WindowCompositionAttribData,
            ) -> windows::core::BOOL,
        >,
    > = std::sync::OnceLock::new();

    let func = *SET_WCA.get_or_init(|| unsafe {
        let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
        let proc_fn = GetProcAddress(user32, s!("SetWindowCompositionAttribute"))?;
        Some(core::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            unsafe extern "system" fn(
                HWND,
                *mut WindowCompositionAttribData,
            ) -> windows::core::BOOL,
        >(proc_fn))
    });

    if let Some(set_wca) = func {
        let mut accent = AccentPolicy {
            accent_state: ACCENT_DISABLED,
            accent_flags: 0,
            gradient_color: 0,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: WCA_ACCENT_POLICY,
            pv_data: (&raw mut accent).cast(),
            cb_data: size_of::<AccentPolicy>(),
        };
        unsafe {
            let _ = set_wca(hwnd, &mut data);
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/win_platform/floating_window_tests.rs"]
mod tests;
