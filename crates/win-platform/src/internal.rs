//! Shared internal Win32 RAII guards, UTF-16 helpers, window utilities, and shell blacklists.

/// Core Windows desktop, taskbar, and shell overlay class names that should never be treated as
/// regular user application windows.
pub(crate) const SHELL_WINDOW_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "ForegroundStaging",
    "MultitaskingViewFrame",
    "XamlExplorerHostIslandWindow",
];

/// Returns `true` when `name` matches one of [`SHELL_WINDOW_CLASSES`] without allocating.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn is_shell_class_utf16(name: &[u16]) -> bool {
    SHELL_WINDOW_CLASSES.iter().any(|&class| {
        name.len() == class.len()
            && name
                .iter()
                .zip(class.bytes())
                .all(|(&unit, b)| unit == u16::from(b))
    })
}

/// Returns `true` when `name` matches one of [`SHELL_WINDOW_CLASSES`].
pub(crate) fn is_shell_class_str(name: &str) -> bool {
    SHELL_WINDOW_CLASSES.contains(&name)
}

/// Encodes `s` as a null-terminated UTF-16 buffer for Win32 `*W` APIs.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn to_wide_null(s: &str) -> Vec<u16> {
    let mut wide: Vec<u16> = s.encode_utf16().collect();
    wide.push(0);
    wide
}

/// Decodes a null-terminated (or fixed-length) UTF-16 slice into a `String`.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn from_wide_null(buf: &[u16]) -> String {
    let end = buf.iter().position(|&ch| ch == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use std::marker::PhantomData;
    use std::sync::OnceLock;
    use std::time::Duration;

    use windows::Win32::Foundation::{
        CloseHandle, ERROR_CLASS_ALREADY_EXISTS, GlobalFree, HANDLE, HGLOBAL, HINSTANCE, HWND,
        RECT, RPC_E_CHANGED_MODE,
    };
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows::Win32::Graphics::Gdi::{
        DeleteDC, DeleteObject, HBITMAP, HDC, HGDIOBJ, MONITOR_DEFAULTTONEAREST, MonitorFromWindow,
        ReleaseDC, SelectObject,
    };
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::System::DataExchange::{CloseClipboard, OpenClipboard};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyIcon, DestroyWindow, HICON, HWND_MESSAGE, RegisterClassExW,
        WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSEXW, WNDPROC,
    };
    use windows::core::{PCWSTR, s, w};

    use crate::{PhysicalRect, WinPlatformError};

    const STANDARD_DPI: f32 = 96.0;

    /// RAII guard calling `CloseHandle` on drop for valid kernel handles.
    pub(crate) struct HandleGuard(pub(crate) HANDLE);

    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                let _ = unsafe { CloseHandle(self.0) };
            }
        }
    }

    /// RAII guard for COM STA initialization (`CoInitializeEx` / `CoUninitialize`).
    pub(crate) struct ComStaGuard {
        should_uninit: bool,
        _not_send: PhantomData<*const ()>,
    }

    impl ComStaGuard {
        /// Initializes COM STA strictly, returning `Err` if initialization fails.
        pub(crate) fn init() -> Result<Self, WinPlatformError> {
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }
                .map(|()| Self {
                    should_uninit: true,
                    _not_send: PhantomData,
                })
                .map_err(|err| {
                    WinPlatformError::PlatformCallFailed(format!("CoInitializeEx: {err}"))
                })
        }

        /// Best-effort COM STA init: uninitializes on drop only if `CoInitializeEx` succeeded
        /// (handles `RPC_E_CHANGED_MODE` safely without mismatched `CoUninitialize`).
        pub(crate) fn init_best_effort() -> Self {
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            if hr.is_ok() {
                Self {
                    should_uninit: true,
                    _not_send: PhantomData,
                }
            } else {
                let _ = hr == RPC_E_CHANGED_MODE;
                Self {
                    should_uninit: false,
                    _not_send: PhantomData,
                }
            }
        }
    }

    impl Drop for ComStaGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                unsafe { CoUninitialize() };
            }
        }
    }

    /// RAII guard calling `CloseClipboard` on drop.
    pub(crate) struct ClipboardLockGuard;

    impl Drop for ClipboardLockGuard {
        fn drop(&mut self) {
            let _ = unsafe { CloseClipboard() };
        }
    }

    /// Opens the system clipboard with short bounded retries for transient sharing locks.
    pub(crate) fn open_clipboard_with_retry(
        retries: usize,
        delay_ms: u64,
    ) -> Result<ClipboardLockGuard, WinPlatformError> {
        let attempts = retries.max(1);
        let mut last_err = None;
        for attempt in 0..attempts {
            match unsafe { OpenClipboard(None) } {
                Ok(()) => return Ok(ClipboardLockGuard),
                Err(err) => {
                    last_err = Some(err);
                    if attempt + 1 < attempts {
                        std::thread::sleep(Duration::from_millis(delay_ms));
                    }
                }
            }
        }
        Err(WinPlatformError::PlatformCallFailed(format!(
            "OpenClipboard failed after {attempts} attempts: {:?}",
            last_err
        )))
    }

    /// RAII guard owning an `HGLOBAL` until disarmed (e.g., after ownership transfer to clipboard).
    pub(crate) struct GlobalMemGuard {
        handle: HGLOBAL,
        armed: bool,
    }

    impl GlobalMemGuard {
        pub(crate) fn new(handle: HGLOBAL) -> Self {
            Self {
                handle,
                armed: true,
            }
        }

        pub(crate) fn disarm(&mut self) {
            self.armed = false;
        }
    }

    impl Drop for GlobalMemGuard {
        fn drop(&mut self) {
            if self.armed && !self.handle.is_invalid() {
                let _ = unsafe { GlobalFree(Some(self.handle)) };
            }
        }
    }

    /// RAII guard calling `GlobalUnlock` on drop for a locked `HGLOBAL`.
    pub(crate) struct GlobalLockGuard {
        handle: HGLOBAL,
        ptr: *mut core::ffi::c_void,
    }

    impl GlobalLockGuard {
        pub(crate) fn lock(handle: HGLOBAL) -> Option<Self> {
            if handle.is_invalid() {
                return None;
            }
            let ptr = unsafe { GlobalLock(handle) };
            if ptr.is_null() {
                return None;
            }
            Some(Self { handle, ptr })
        }

        pub(crate) fn as_ptr(&self) -> *const u8 {
            self.ptr.cast::<u8>()
        }

        pub(crate) fn as_mut_ptr(&mut self) -> *mut u8 {
            self.ptr.cast::<u8>()
        }
    }

    impl Drop for GlobalLockGuard {
        fn drop(&mut self) {
            let _ = unsafe { GlobalUnlock(self.handle) };
        }
    }

    /// RAII guard calling `ReleaseDC(None, hdc)` on drop.
    pub(crate) struct ScreenDcGuard(pub(crate) HDC);

    impl Drop for ScreenDcGuard {
        fn drop(&mut self) {
            if !self.0.0.is_null() {
                let _ = unsafe { ReleaseDC(None, self.0) };
            }
        }
    }

    /// RAII guard calling `DeleteDC(hdc)` on drop.
    pub(crate) struct MemDcGuard(pub(crate) HDC);

    impl Drop for MemDcGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                let _ = unsafe { DeleteDC(self.0) };
            }
        }
    }

    /// RAII guard calling `DeleteObject(hbitmap)` on drop.
    pub(crate) struct BitmapGuard(pub(crate) HBITMAP);

    impl Drop for BitmapGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                let _ = unsafe { DeleteObject(HGDIOBJ(self.0.0)) };
            }
        }
    }

    /// RAII guard calling `DestroyIcon(hicon)` on drop.
    pub(crate) struct IconGuard(pub(crate) HICON);

    impl Drop for IconGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                let _ = unsafe { DestroyIcon(self.0) };
            }
        }
    }

    /// RAII guard restoring the previously selected GDI object into `dc`.
    pub(crate) struct SelectObjectGuard {
        dc: HDC,
        prev: HGDIOBJ,
    }

    impl SelectObjectGuard {
        pub(crate) fn select(dc: HDC, obj: HGDIOBJ) -> Self {
            let prev = unsafe { SelectObject(dc, obj) };
            Self { dc, prev }
        }
    }

    impl Drop for SelectObjectGuard {
        fn drop(&mut self) {
            if !self.prev.0.is_null() {
                let _ = unsafe { SelectObject(self.dc, self.prev) };
            }
        }
    }

    /// RAII guard calling `DestroyWindow` on drop if the HWND is still valid.
    pub(crate) struct WindowGuard(HWND);

    impl WindowGuard {
        pub(crate) fn hwnd(&self) -> HWND {
            self.0
        }
    }

    impl Drop for WindowGuard {
        fn drop(&mut self) {
            if !self.0.0.is_null() {
                let _ = unsafe { DestroyWindow(self.0) };
                self.0 = HWND::default();
            }
        }
    }

    /// Registers a message-only window class (idempotently) and creates an `HWND_MESSAGE` window
    /// wrapped in a [`WindowGuard`].
    pub(crate) fn create_message_window(
        class_name: PCWSTR,
        window_name: PCWSTR,
        wnd_proc: WNDPROC,
    ) -> Result<WindowGuard, WinPlatformError> {
        let hmodule = unsafe { GetModuleHandleW(None) }
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        let hinstance = HINSTANCE(hmodule.0);
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: wnd_proc,
            hInstance: hinstance,
            lpszClassName: class_name,
            ..Default::default()
        };
        if unsafe { RegisterClassExW(&wc) } == 0 {
            let last = windows::core::Error::from_thread();
            if last.code() != ERROR_CLASS_ALREADY_EXISTS.into() {
                return Err(WinPlatformError::PlatformCallFailed(last.to_string()));
            }
        }
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class_name,
                window_name,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(hinstance),
                None,
            )
        }
        .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        Ok(WindowGuard(hwnd))
    }

    /// Clears Windows 11 transparent accent gradient policy via `SetWindowCompositionAttribute`.
    pub(crate) fn clear_accent_policy(hwnd: HWND) {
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

        static SET_WCA: OnceLock<
            Option<
                unsafe extern "system" fn(
                    HWND,
                    *mut WindowCompositionAttribData,
                ) -> windows::core::BOOL,
            >,
        > = OnceLock::new();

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

    /// Returns `true` if DWM reports `hwnd` as cloaked (e.g. UWP background or other virtual desktop).
    pub(crate) fn is_window_cloaked(hwnd: HWND) -> bool {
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

    /// Converts a Win32 `RECT` into a [`PhysicalRect`].
    pub(crate) fn rect_from_win32(rect: RECT) -> PhysicalRect {
        PhysicalRect::new(
            rect.left,
            rect.top,
            rect.right.saturating_sub(rect.left),
            rect.bottom.saturating_sub(rect.top),
        )
    }

    /// Returns the effective DPI scale factor for the monitor hosting `hwnd`.
    ///
    /// Prefers `GetDpiForMonitor(MDT_EFFECTIVE_DPI)` over `GetDpiForWindow` so DPI-unaware
    /// target windows still report the host monitor's true physical scale factor.
    pub(crate) fn monitor_dpi_scale_for_hwnd(hwnd: HWND) -> f32 {
        let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut dpi_x = 0_u32;
        let mut dpi_y = 0_u32;
        let dpi = if !hmon.0.is_null()
            && unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.is_ok()
            && dpi_x > 0
        {
            dpi_x
        } else {
            unsafe { GetDpiForWindow(hwnd) }
        };
        if dpi == 0 {
            1.0
        } else {
            (dpi as f32 / STANDARD_DPI).clamp(1.0, 4.0)
        }
    }
}

#[cfg(target_os = "windows")]
pub(crate) use windows_impl::*;
