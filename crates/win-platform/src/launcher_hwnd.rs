use crate::{PlatformWindowHandle, WinPlatformError};

#[cfg(target_os = "windows")]
use crate::hwnd::{apply_topmost_frame, to_hwnd};
#[cfg(target_os = "windows")]
use std::sync::OnceLock;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dwm::{
    DWMNCRP_DISABLED, DWMSBT_NONE, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DwmSetWindowAttribute,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, HTCLIENT, MA_ACTIVATE, SetWindowLongPtrW,
    WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WS_BORDER,
    WS_CAPTION, WS_DLGFRAME, WS_EX_APPWINDOW, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_STATICEDGE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_EX_WINDOWEDGE, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};
#[cfg(target_os = "windows")]
use windows::core::{s, w};

#[cfg(target_os = "windows")]
const LAUNCHER_SUBCLASS_ID: usize = 0x574E_4C43;
#[cfg(target_os = "windows")]
const WCA_ACCENT_POLICY: i32 = 19;
#[cfg(target_os = "windows")]
const ACCENT_DISABLED: i32 = 0;

const STYLE_CAPTION: u32 = 0x00C0_0000;
const STYLE_THICKFRAME: u32 = 0x0004_0000;
const STYLE_BORDER: u32 = 0x0080_0000;
const STYLE_DLGFRAME: u32 = 0x0040_0000;
const STYLE_SYSMENU: u32 = 0x0008_0000;
const STYLE_POPUP: u32 = 0x8000_0000;

const EX_STYLE_APPWINDOW: u32 = 0x0004_0000;
const EX_STYLE_NOACTIVATE: u32 = 0x0800_0000;
const EX_STYLE_TRANSPARENT: u32 = 0x0000_0020;
const EX_STYLE_LAYERED: u32 = 0x0008_0000;
const EX_STYLE_WINDOWEDGE: u32 = 0x0000_0100;
const EX_STYLE_CLIENTEDGE: u32 = 0x0000_0200;
const EX_STYLE_STATICEDGE: u32 = 0x0002_0000;
const EX_STYLE_DLGMODALFRAME: u32 = 0x0000_0001;
const EX_STYLE_TOPMOST: u32 = 0x0000_0008;
const EX_STYLE_TOOLWINDOW: u32 = 0x0000_0080;

#[allow(dead_code)]
fn compute_launcher_style(current: u32) -> u32 {
    (current & !(STYLE_CAPTION | STYLE_THICKFRAME | STYLE_BORDER | STYLE_DLGFRAME | STYLE_SYSMENU))
        | STYLE_POPUP
}

#[allow(dead_code)]
fn compute_launcher_ex_style(current: u32) -> u32 {
    (current
        & !(EX_STYLE_APPWINDOW
            | EX_STYLE_NOACTIVATE
            | EX_STYLE_TRANSPARENT
            | EX_STYLE_LAYERED
            | EX_STYLE_WINDOWEDGE
            | EX_STYLE_CLIENTEDGE
            | EX_STYLE_STATICEDGE
            | EX_STYLE_DLGMODALFRAME))
        | EX_STYLE_TOPMOST
        | EX_STYLE_TOOLWINDOW
}

/// Configures `launcher_win` as a fully transparent, shadowless, focusable, interactive topmost
/// canvas with DWM non-client frame/backdrop/border/accent explicitly disabled and guaranteed
/// `HTCLIENT` hit-testing.
pub fn configure_launcher_window(handle: PlatformWindowHandle) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        apply_launcher_ex_style(hwnd);
        apply_launcher_dwm_no_shadow(hwnd);
        install_launcher_subclass(hwnd)?;
        let res = apply_topmost_frame(hwnd);
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 };
        let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 };
        let has_noredir = (ex_style & WS_EX_NOREDIRECTIONBITMAP.0) != 0;
        tracing::debug!(
            style = format_args!("0x{style:08X}"),
            ex_style = format_args!("0x{ex_style:08X}"),
            has_noredir,
            "[launcher-hwnd] configured shadowless transparent interactive canvas"
        );
        res
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = handle;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Idempotently reapplies DWM shadowless attributes and clears accent policy so Windows 11 DWM
/// cannot re-attach a rectangular frame shadow when `launcher_win` is shown.
pub fn reapply_launcher_dwm_no_shadow(
    handle: PlatformWindowHandle,
) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        apply_launcher_dwm_no_shadow(hwnd);
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = handle;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
fn apply_launcher_ex_style(hwnd: HWND) {
    debug_assert_eq!(STYLE_CAPTION, WS_CAPTION.0);
    debug_assert_eq!(STYLE_THICKFRAME, WS_THICKFRAME.0);
    debug_assert_eq!(STYLE_BORDER, WS_BORDER.0);
    debug_assert_eq!(STYLE_DLGFRAME, WS_DLGFRAME.0);
    debug_assert_eq!(STYLE_SYSMENU, WS_SYSMENU.0);
    debug_assert_eq!(STYLE_POPUP, WS_POPUP.0);

    debug_assert_eq!(EX_STYLE_APPWINDOW, WS_EX_APPWINDOW.0);
    debug_assert_eq!(EX_STYLE_NOACTIVATE, WS_EX_NOACTIVATE.0);
    debug_assert_eq!(EX_STYLE_TRANSPARENT, WS_EX_TRANSPARENT.0);
    debug_assert_eq!(EX_STYLE_LAYERED, WS_EX_LAYERED.0);
    debug_assert_eq!(EX_STYLE_WINDOWEDGE, WS_EX_WINDOWEDGE.0);
    debug_assert_eq!(EX_STYLE_CLIENTEDGE, WS_EX_CLIENTEDGE.0);
    debug_assert_eq!(EX_STYLE_STATICEDGE, WS_EX_STATICEDGE.0);
    debug_assert_eq!(EX_STYLE_DLGMODALFRAME, WS_EX_DLGMODALFRAME.0);
    debug_assert_eq!(EX_STYLE_TOPMOST, WS_EX_TOPMOST.0);
    debug_assert_eq!(EX_STYLE_TOOLWINDOW, WS_EX_TOOLWINDOW.0);
    unsafe {
        let current_style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let _ = SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            compute_launcher_style(current_style) as isize,
        );
        let current_ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let next_ex = compute_launcher_ex_style(current_ex);
        let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_ex as isize);
    }
}

#[cfg(target_os = "windows")]
fn cached_set_wca()
-> Option<unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> windows::core::BOOL>
{
    static SET_WCA: OnceLock<
        Option<
            unsafe extern "system" fn(
                HWND,
                *mut WindowCompositionAttribData,
            ) -> windows::core::BOOL,
        >,
    > = OnceLock::new();
    *SET_WCA.get_or_init(|| unsafe {
        let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
        let proc_fn = GetProcAddress(user32, s!("SetWindowCompositionAttribute"))?;
        Some(core::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            unsafe extern "system" fn(
                HWND,
                *mut WindowCompositionAttribData,
            ) -> windows::core::BOOL,
        >(proc_fn))
    })
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct WindowCompositionAttribData {
    attrib: i32,
    pv_data: *mut core::ffi::c_void,
    cb_data: usize,
}

#[cfg(target_os = "windows")]
fn apply_launcher_dwm_no_shadow(hwnd: HWND) {
    #[repr(C)]
    struct AccentPolicy {
        accent_state: i32,
        accent_flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }

    unsafe {
        // Unconditionally disable DWM non-client rendering/shadow on the HWND.
        // Never call DwmExtendFrameIntoClientArea with -1 or non-zero margins here.
        let policy = DWMNCRP_DISABLED;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            (&raw const policy).cast(),
            size_of_val(&policy) as u32,
        );

        let corner = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner).cast(),
            size_of_val(&corner) as u32,
        );

        let border_color = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&raw const border_color).cast(),
            size_of_val(&border_color) as u32,
        );

        // Explicitly turn off Win11 Mica/Acrylic system backdrop.
        let backdrop = DWMSBT_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const backdrop).cast(),
            size_of_val(&backdrop) as u32,
        );

        // Cancel GPUI's ACCENT_ENABLE_TRANSPARENTGRADIENT (state=2), which causes a faint
        // rectangular gray box on Win11 while DirectComposition alpha stays transparent.
        if let Some(set_wca) = cached_set_wca() {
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
            let _ = set_wca(hwnd, &mut data);
        }
    }
}

#[cfg(target_os = "windows")]
fn install_launcher_subclass(hwnd: HWND) -> Result<(), WinPlatformError> {
    let ok =
        unsafe { SetWindowSubclass(hwnd, Some(launcher_subclass_proc), LAUNCHER_SUBCLASS_ID, 0) };
    if !ok.as_bool() {
        return Err(WinPlatformError::PlatformCallFailed(
            "SetWindowSubclass failed for launcher_win".to_string(),
        ));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn launcher_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    uid_subclass: usize,
    _dw_ref_data: usize,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_NCCALCSIZE if wparam.0 != 0 => return LRESULT(0),
        WM_NCHITTEST => return LRESULT(HTCLIENT as isize),
        WM_MOUSEACTIVATE => return LRESULT(MA_ACTIVATE as isize),
        WM_NCDESTROY => {
            let _ =
                unsafe { RemoveWindowSubclass(hwnd, Some(launcher_subclass_proc), uid_subclass) };
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
#[path = "../../../tests/win_platform/launcher_hwnd_tests.rs"]
mod tests;
