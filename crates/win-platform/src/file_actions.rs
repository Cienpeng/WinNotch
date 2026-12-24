use std::path::{Path, PathBuf};

use crate::WinPlatformError;
use crate::drag_out::clean_windows_path_str;

#[cfg(target_os = "windows")]
use std::marker::PhantomData;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt as _;
#[cfg(target_os = "windows")]
use std::time::Duration;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
#[cfg(target_os = "windows")]
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Ole::CF_HDROP;
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::{DROPFILES, ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
#[cfg(target_os = "windows")]
use windows::core::PCWSTR;

const DROPFILES_HEADER_SIZE: usize = 20;

/// Serializes paths into a standard Win32 `CF_HDROP` (`DROPFILES` + double-null UTF-16LE) payload.
pub(crate) fn build_cf_hdrop_bytes(paths: &[PathBuf]) -> Vec<u8> {
    #[cfg(target_os = "windows")]
    debug_assert_eq!(size_of::<DROPFILES>(), DROPFILES_HEADER_SIZE);

    let mut out = Vec::with_capacity(DROPFILES_HEADER_SIZE + paths.len() * 64);
    // DROPFILES { pFiles: 20, pt.x: 0, pt.y: 0, fNC: 0, fWide: 1 }
    out.extend_from_slice(&(DROPFILES_HEADER_SIZE as u32).to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&1i32.to_le_bytes());

    for path in paths {
        let clean = clean_windows_path_str(path);
        if clean.trim().is_empty() {
            continue;
        }
        for unit in clean.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Writes real file objects (`CF_HDROP`) to the Windows clipboard so `Ctrl+V` pastes files.
///
/// Callers should run this on a background thread (outside any GPUI `App` borrow) because
/// `OpenClipboard` retries with short sleeps and clipboard updates can dispatch window messages.
pub fn copy_files_to_clipboard(paths: &[PathBuf]) -> Result<usize, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let valid_paths: Vec<PathBuf> = paths.iter().filter(|p| p.exists()).cloned().collect();
        if valid_paths.is_empty() {
            return Err(WinPlatformError::PlatformCallFailed(
                "no existing files to copy".to_owned(),
            ));
        }

        let payload = build_cf_hdrop_bytes(&valid_paths);
        let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, payload.len()) }
            .map_err(|err| WinPlatformError::PlatformCallFailed(format!("GlobalAlloc: {err}")))?;
        let mut mem_guard = GlobalMemGuard::new(hglobal);

        let locked = unsafe { GlobalLock(hglobal) };
        if locked.is_null() {
            return Err(WinPlatformError::PlatformCallFailed(
                "GlobalLock returned null".to_owned(),
            ));
        }
        unsafe {
            core::ptr::copy_nonoverlapping(payload.as_ptr(), locked.cast::<u8>(), payload.len());
            let _ = GlobalUnlock(hglobal);
        }

        let _clipboard = open_clipboard_with_retry()?;
        unsafe { EmptyClipboard() }.map_err(|err| {
            WinPlatformError::PlatformCallFailed(format!("EmptyClipboard: {err}"))
        })?;
        unsafe { SetClipboardData(u32::from(CF_HDROP.0), Some(HANDLE(hglobal.0))) }.map_err(
            |err| WinPlatformError::PlatformCallFailed(format!("SetClipboardData: {err}")),
        )?;
        // Clipboard now owns the HGLOBAL; disarm so Drop does not free it.
        mem_guard.disarm();
        Ok(valid_paths.len())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = paths;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Opens Windows Explorer and highlights the specified file or folder on a dedicated
/// short-lived background STA thread so the calling UI thread never pumps COM/Shell messages.
pub fn reveal_in_explorer(path: &Path) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        if !path.exists() {
            return Err(WinPlatformError::PlatformCallFailed(
                "target path no longer exists".to_owned(),
            ));
        }

        let clean = clean_windows_path_str(path);
        std::thread::Builder::new()
            .name("win-reveal-explorer".to_owned())
            .spawn(move || reveal_in_explorer_on_bg_thread(&clean))
            .map_err(|err| {
                WinPlatformError::PlatformCallFailed(format!(
                    "failed to spawn reveal_in_explorer thread: {err}"
                ))
            })?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
fn reveal_in_explorer_on_bg_thread(clean: &str) {
    let mut wide: Vec<u16> = clean.encode_utf16().collect();
    wide.push(0);

    if let Ok(_com) = ComStaGuard::init() {
        let pidl = unsafe { ILCreateFromPathW(PCWSTR(wide.as_ptr())) };
        if !pidl.is_null() {
            let result = unsafe { SHOpenFolderAndSelectItems(pidl.cast_const(), None, 0) };
            unsafe { ILFree(Some(pidl.cast_const())) };
            if result.is_ok() {
                return;
            }
            tracing::debug!(
                ?result,
                path = clean,
                "SHOpenFolderAndSelectItems failed on bg STA thread; falling back to explorer.exe"
            );
        }
    } else {
        tracing::debug!(
            path = clean,
            "CoInitializeEx STA failed on bg thread; falling back to explorer.exe"
        );
    }

    let select_arg = format!("/select,\"{}\"", clean.replace('"', ""));
    if let Err(err) = std::process::Command::new("explorer.exe")
        .raw_arg(select_arg)
        .spawn()
    {
        tracing::warn!(?err, path = clean, "explorer.exe /select fallback failed");
    }
}

#[cfg(target_os = "windows")]
struct ComStaGuard(PhantomData<*const ()>);

#[cfg(target_os = "windows")]
impl ComStaGuard {
    fn init() -> Result<Self, WinPlatformError> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }
            .map(|()| Self(PhantomData))
            .map_err(|err| WinPlatformError::PlatformCallFailed(format!("CoInitializeEx: {err}")))
    }
}

#[cfg(target_os = "windows")]
impl Drop for ComStaGuard {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

#[cfg(target_os = "windows")]
struct GlobalMemGuard {
    handle: HGLOBAL,
    armed: bool,
}

#[cfg(target_os = "windows")]
impl GlobalMemGuard {
    fn new(handle: HGLOBAL) -> Self {
        Self {
            handle,
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

#[cfg(target_os = "windows")]
impl Drop for GlobalMemGuard {
    fn drop(&mut self) {
        if self.armed && !self.handle.is_invalid() {
            let _ = unsafe { GlobalFree(Some(self.handle)) };
        }
    }
}

#[cfg(target_os = "windows")]
struct ClipboardGuard;

#[cfg(target_os = "windows")]
impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

#[cfg(target_os = "windows")]
fn open_clipboard_with_retry() -> Result<ClipboardGuard, WinPlatformError> {
    let mut last_err = None;
    for attempt in 0..5 {
        match unsafe { OpenClipboard(None) } {
            Ok(()) => return Ok(ClipboardGuard),
            Err(err) => {
                last_err = Some(err);
                if attempt < 4 {
                    std::thread::sleep(Duration::from_millis(15));
                }
            }
        }
    }
    Err(WinPlatformError::PlatformCallFailed(format!(
        "OpenClipboard failed after retries: {:?}",
        last_err
    )))
}

#[cfg(test)]
#[path = "../../../tests/win_platform/file_actions_tests.rs"]
mod tests;
