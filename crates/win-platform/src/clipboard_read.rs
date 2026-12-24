#[cfg(target_os = "windows")]
use std::path::Path;

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{CloseHandle, HANDLE, HGLOBAL};
#[cfg(target_os = "windows")]
use windows::Win32::System::DataExchange::{
    GetClipboardData, IsClipboardFormatAvailable, RegisterClipboardFormatW,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
#[cfg(target_os = "windows")]
use windows::Win32::System::Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT};
#[cfg(target_os = "windows")]
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
#[cfg(target_os = "windows")]
use windows::core::{PWSTR, w};

#[cfg(target_os = "windows")]
const MAX_TEXT_BYTES: usize = 512 * 1024;
#[cfg(target_os = "windows")]
const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;
#[cfg(target_os = "windows")]
const MAX_DIB_BYTES: usize = 64 * 1024 * 1024;

/// Reads an image currently on the system clipboard as PNG bytes without modifying clipboard state.
///
/// Prefers the native `PNG` format when available and falls back to `CF_DIBV5` / `CF_DIB`.
/// Returns `Ok(None)` when the clipboard holds no readable image data.
pub fn read_clipboard_image_png() -> Result<Option<(Vec<u8>, u32, u32)>, crate::WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let fmt_png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
        let raw = {
            let _guard = crate::clipboard_io::open_clipboard_with_retry(3, 15)?;
            read_open_clipboard_image(fmt_png)
        };
        let Some(raw) = raw else {
            return Ok(None);
        };
        match raw {
            RawClipboardData::Png(bytes) => {
                let Some((width, height)) = crate::dib_png::png_dimensions(&bytes) else {
                    return Ok(None);
                };
                Ok(Some((bytes, width, height)))
            }
            RawClipboardData::Dib(dib_bytes) => {
                let (png, width, height) = crate::dib_png::dib_to_png(&dib_bytes)?;
                Ok(Some((png, width, height)))
            }
            RawClipboardData::Text(_) => Ok(None),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(crate::WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
fn read_open_clipboard_image(fmt_png: u32) -> Option<RawClipboardData> {
    if fmt_png != 0
        && unsafe { IsClipboardFormatAvailable(fmt_png) }.is_ok()
        && let Some(bytes) = read_format_bytes(fmt_png, MAX_IMAGE_BYTES)
        && !bytes.is_empty()
    {
        return Some(RawClipboardData::Png(bytes));
    }

    for dib_fmt in [u32::from(CF_DIBV5.0), u32::from(CF_DIB.0)] {
        if unsafe { IsClipboardFormatAvailable(dib_fmt) }.is_ok()
            && let Some(bytes) = read_format_bytes(dib_fmt, MAX_DIB_BYTES)
            && !bytes.is_empty()
        {
            return Some(RawClipboardData::Dib(bytes));
        }
    }
    None
}

#[cfg(target_os = "windows")]
pub(super) enum RawClipboardData {
    Text(String),
    Png(Vec<u8>),
    Dib(Vec<u8>),
}

#[cfg(target_os = "windows")]
pub(super) fn should_capture_open_clipboard(fmt_exclude: u32, fmt_can_history: u32) -> bool {
    if fmt_exclude != 0 && unsafe { IsClipboardFormatAvailable(fmt_exclude) }.is_ok() {
        return false;
    }
    if fmt_can_history != 0 && unsafe { IsClipboardFormatAvailable(fmt_can_history) }.is_ok() {
        let Some(bytes) = read_format_bytes(fmt_can_history, 16) else {
            return false;
        };
        let Some(dword) = bytes
            .get(..4)
            .and_then(|s| s.try_into().ok())
            .map(u32::from_le_bytes)
        else {
            return false;
        };
        if dword == 0 {
            return false;
        }
    }
    unsafe { IsClipboardFormatAvailable(u32::from(CF_HDROP.0)) }.is_err()
}

#[cfg(target_os = "windows")]
pub(super) fn read_open_clipboard_payload(fmt_png: u32) -> Option<RawClipboardData> {
    if unsafe { IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT.0)) }.is_ok()
        && let Some(text) = read_unicode_text(MAX_TEXT_BYTES)
        && !text.trim().is_empty()
    {
        return Some(RawClipboardData::Text(text));
    }

    if fmt_png != 0
        && unsafe { IsClipboardFormatAvailable(fmt_png) }.is_ok()
        && let Some(bytes) = read_format_bytes(fmt_png, MAX_IMAGE_BYTES)
        && !bytes.is_empty()
    {
        return Some(RawClipboardData::Png(bytes));
    }

    for dib_fmt in [u32::from(CF_DIBV5.0), u32::from(CF_DIB.0)] {
        if unsafe { IsClipboardFormatAvailable(dib_fmt) }.is_ok()
            && let Some(bytes) = read_format_bytes(dib_fmt, MAX_DIB_BYTES)
            && !bytes.is_empty()
        {
            return Some(RawClipboardData::Dib(bytes));
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn read_unicode_text(max_bytes: usize) -> Option<String> {
    let handle = unsafe { GetClipboardData(u32::from(CF_UNICODETEXT.0)) }.ok()?;
    let hglobal = HGLOBAL(handle.0);
    if hglobal.is_invalid() {
        return None;
    }
    let size = unsafe { GlobalSize(hglobal) };
    if size == 0 || size > max_bytes {
        return None;
    }
    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        return None;
    }
    let unit_len = size / 2;
    let text = if unit_len == 0 {
        None
    } else {
        // SAFETY: `GlobalLock` returned a valid pointer spanning at least `unit_len` UTF-16 units;
        // decode directly from the locked slice without intermediate byte/u16 Vec copies.
        let units = unsafe { core::slice::from_raw_parts(ptr.cast::<u16>(), unit_len) };
        let nul_pos = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        Some(String::from_utf16_lossy(&units[..nul_pos]))
    };
    let _ = unsafe { GlobalUnlock(hglobal) };
    text
}

#[cfg(target_os = "windows")]
fn read_format_bytes(format: u32, max_bytes: usize) -> Option<Vec<u8>> {
    let handle = unsafe { GetClipboardData(format) }.ok()?;
    let hglobal = HGLOBAL(handle.0);
    if hglobal.is_invalid() {
        return None;
    }
    let size = unsafe { GlobalSize(hglobal) };
    if size == 0 || size > max_bytes {
        return None;
    }
    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        return None;
    }
    let bytes = unsafe { core::slice::from_raw_parts(ptr.cast::<u8>(), size).to_vec() };
    let _ = unsafe { GlobalUnlock(hglobal) };
    Some(bytes)
}

#[cfg(target_os = "windows")]
struct HandleGuard(HANDLE);

#[cfg(target_os = "windows")]
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(target_os = "windows")]
pub(super) fn query_foreground_app_name() -> Option<String> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    let _ = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let _guard = HandleGuard(handle);

    let mut buf = [0u16; 260];
    let mut len = buf.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .ok()?;
    let path_str = String::from_utf16_lossy(&buf[..len as usize]);
    let stem = Path::new(&path_str)
        .file_stem()
        .and_then(|s| s.to_str())?
        .trim();
    friendly_process_name(stem)
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn friendly_process_name(stem: &str) -> Option<String> {
    let stem = stem.trim();
    if stem.is_empty() {
        return None;
    }
    let mapped = match stem.to_ascii_lowercase().as_str() {
        "code" | "code - insiders" => "VS Code",
        "msedge" => "Edge",
        "chrome" => "Chrome",
        "firefox" => "Firefox",
        "wechat" | "weixin" => "微信",
        "qq" => "QQ",
        "windowsterminal" | "wt" => "Terminal",
        "powershell" | "pwsh" => "PowerShell",
        "explorer" => "资源管理器",
        "notepad" => "记事本",
        "feishu" | "lark" => "飞书",
        "dingtalk" => "钉钉",
        _ => return Some(stem.to_owned()),
    };
    Some(mapped.to_owned())
}

#[cfg(test)]
#[path = "../../../tests/win_platform/clipboard_read_tests.rs"]
mod tests;
