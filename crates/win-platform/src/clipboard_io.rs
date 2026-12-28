use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::oneshot;

use crate::WinPlatformError;

#[cfg(target_os = "windows")]
use crate::internal::{
    GlobalLockGuard, GlobalMemGuard, open_clipboard_with_retry as open_clipboard_internal,
};
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::HANDLE;
#[cfg(target_os = "windows")]
use windows::Win32::System::DataExchange::{
    EmptyClipboard, GetClipboardSequenceNumber, RegisterClipboardFormatW, SetClipboardData,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc};
#[cfg(target_os = "windows")]
use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT};
#[cfg(target_os = "windows")]
use windows::core::w;

/// Async receiver delivering the result of a background clipboard write operation.
pub type ClipboardWriteReceiver = oneshot::Receiver<Result<(), WinPlatformError>>;

static CLIPBOARD_WRITE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static SELF_WRITE_ACTIVE: AtomicBool = AtomicBool::new(false);
static LAST_SELF_SEQ_A: AtomicU32 = AtomicU32::new(0);
static LAST_SELF_SEQ_B: AtomicU32 = AtomicU32::new(0);
static LAST_SELF_WRITE_MS: AtomicU64 = AtomicU64::new(0);

const SELF_WRITE_WINDOW_MS: u64 = 1500;

/// RAII guard ensuring `SELF_WRITE_ACTIVE` is always cleared even if a write closure panics.
struct SelfWriteActiveGuard;

impl SelfWriteActiveGuard {
    fn enter() -> Self {
        SELF_WRITE_ACTIVE.store(true, Ordering::SeqCst);
        Self
    }
}

impl Drop for SelfWriteActiveGuard {
    fn drop(&mut self) {
        SELF_WRITE_ACTIVE.store(false, Ordering::SeqCst);
    }
}

/// Returns `true` if `seq` matches a clipboard write initiated by this process.
pub(crate) fn is_self_clipboard_write(seq: u32) -> bool {
    if SELF_WRITE_ACTIVE.load(Ordering::SeqCst) {
        return true;
    }
    if seq == 0 {
        return false;
    }
    let last_ms = LAST_SELF_WRITE_MS.load(Ordering::SeqCst);
    if now_ms().saturating_sub(last_ms) > SELF_WRITE_WINDOW_MS {
        return false;
    }
    seq == LAST_SELF_SEQ_A.load(Ordering::SeqCst) || seq == LAST_SELF_SEQ_B.load(Ordering::SeqCst)
}

/// Writes UTF-8 text (`CF_UNICODETEXT`) to the Windows clipboard on a dedicated background thread.
pub fn write_text_to_clipboard(text: &str) -> Result<(), WinPlatformError> {
    let owned = text.to_owned();
    let _rx = write_text_to_clipboard_async(owned)?;
    Ok(())
}

/// Writes UTF-8 text on a background thread and resolves when `SetClipboardData` completes.
pub fn write_text_to_clipboard_async(
    text: String,
) -> Result<ClipboardWriteReceiver, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        if text.is_empty() {
            return Err(WinPlatformError::PlatformCallFailed(
                "cannot copy empty text".to_owned(),
            ));
        }
        let (tx, rx) = oneshot::channel();
        std::thread::Builder::new()
            .name("win-clipboard-write-text".to_owned())
            .spawn(move || {
                let res = write_text_on_bg_thread(&text);
                if let Err(ref err) = res {
                    tracing::warn!(?err, "[clipboard-io] failed to write text to clipboard");
                }
                let _ = tx.send(res);
            })
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        Ok(rx)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = text;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Writes a PNG image (`PNG` + `CF_DIB`) to the Windows clipboard on a dedicated background thread.
pub fn write_image_to_clipboard(png_bytes: &[u8]) -> Result<(), WinPlatformError> {
    let _rx = write_image_to_clipboard_async(png_bytes.to_vec())?;
    Ok(())
}

/// Writes a PNG image (`PNG` + `CF_DIB`) on a background thread and resolves on completion.
pub fn write_image_to_clipboard_async(
    png_bytes: Vec<u8>,
) -> Result<ClipboardWriteReceiver, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        if png_bytes.is_empty() {
            return Err(WinPlatformError::PlatformCallFailed(
                "cannot copy empty image".to_owned(),
            ));
        }
        let (tx, rx) = oneshot::channel();
        std::thread::Builder::new()
            .name("win-clipboard-write-img".to_owned())
            .spawn(move || {
                let res = write_image_on_bg_thread(&png_bytes);
                if let Err(ref err) = res {
                    tracing::warn!(?err, "[clipboard-io] failed to write image to clipboard");
                }
                let _ = tx.send(res);
            })
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        Ok(rx)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = png_bytes;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
fn encode_clipboard_utf16_le(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity((text.len() + 1) * 2);
    let mut prev_cr = false;
    let mut buf = [0_u16; 2];
    for ch in text.chars() {
        match ch {
            '\0' => {
                out.extend_from_slice(&(b' ' as u16).to_le_bytes());
                prev_cr = false;
            }
            '\r' => {
                out.extend_from_slice(&(b'\r' as u16).to_le_bytes());
                out.extend_from_slice(&(b'\n' as u16).to_le_bytes());
                prev_cr = true;
            }
            '\n' => {
                if !prev_cr {
                    out.extend_from_slice(&(b'\r' as u16).to_le_bytes());
                    out.extend_from_slice(&(b'\n' as u16).to_le_bytes());
                }
                prev_cr = false;
            }
            _ => {
                for unit in ch.encode_utf16(&mut buf) {
                    out.extend_from_slice(&unit.to_le_bytes());
                }
                prev_cr = false;
            }
        }
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[cfg(target_os = "windows")]
fn write_text_on_bg_thread(text: &str) -> Result<(), WinPlatformError> {
    let utf16_bytes = encode_clipboard_utf16_le(text);

    with_self_write_guard(
        || {
            let _clipboard = open_clipboard_internal(3, 20)?;
            unsafe { EmptyClipboard() }.map_err(|err| {
                WinPlatformError::PlatformCallFailed(format!("EmptyClipboard: {err}"))
            })?;
            set_clipboard_bytes(&utf16_bytes, u32::from(CF_UNICODETEXT.0))?;
            LAST_SELF_SEQ_A.store(unsafe { GetClipboardSequenceNumber() }, Ordering::SeqCst);
            Ok(())
        },
        || unsafe { GetClipboardSequenceNumber() },
    )
}

#[cfg(target_os = "windows")]
fn write_image_on_bg_thread(png_bytes: &[u8]) -> Result<(), WinPlatformError> {
    let (width, height, rgba) = crate::dib_png::decode_png_rgba_checked(png_bytes)?;
    let dib_len = crate::dib_png::dib_byte_len(width, height)?;

    // Build CF_DIB directly into the clipboard HGLOBAL so we avoid an intermediate ~33 MiB Vec on 4K images.
    let dib_hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, dib_len.max(1)) }
        .map_err(|err| WinPlatformError::PlatformCallFailed(format!("GlobalAlloc: {err}")))?;
    let mut dib_mem_guard = GlobalMemGuard::new(dib_hglobal);
    {
        let mut locked = GlobalLockGuard::lock(dib_hglobal).ok_or_else(|| {
            WinPlatformError::PlatformCallFailed("GlobalLock returned null".to_owned())
        })?;
        let dst = unsafe { core::slice::from_raw_parts_mut(locked.as_mut_ptr(), dib_len) };
        crate::dib_png::write_rgba_as_dib_into(width, height, &rgba, dst);
    }
    drop(rgba);

    let png_fmt = unsafe { RegisterClipboardFormatW(w!("PNG")) };

    with_self_write_guard(
        || {
            let _clipboard = open_clipboard_internal(3, 20)?;
            unsafe { EmptyClipboard() }.map_err(|err| {
                WinPlatformError::PlatformCallFailed(format!("EmptyClipboard: {err}"))
            })?;
            if png_fmt != 0 {
                set_clipboard_bytes(png_bytes, png_fmt)?;
            }
            unsafe { SetClipboardData(u32::from(CF_DIB.0), Some(HANDLE(dib_hglobal.0))) }.map_err(
                |err| WinPlatformError::PlatformCallFailed(format!("SetClipboardData: {err}")),
            )?;
            dib_mem_guard.disarm();
            LAST_SELF_SEQ_A.store(unsafe { GetClipboardSequenceNumber() }, Ordering::SeqCst);
            Ok(())
        },
        || unsafe { GetClipboardSequenceNumber() },
    )
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn with_self_write_guard<F, S>(f: F, read_seq: S) -> Result<(), WinPlatformError>
where
    F: FnOnce() -> Result<(), WinPlatformError>,
    S: FnOnce() -> u32,
{
    let lock = CLIPBOARD_WRITE_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock.lock().map_err(|_| {
        WinPlatformError::PlatformCallFailed("clipboard write lock poisoned".into())
    })?;
    let _active = SelfWriteActiveGuard::enter();
    let result = f();
    if result.is_ok() {
        LAST_SELF_SEQ_B.store(read_seq(), Ordering::SeqCst);
        LAST_SELF_WRITE_MS.store(now_ms(), Ordering::SeqCst);
    }
    result
}

#[cfg(target_os = "windows")]
fn set_clipboard_bytes(payload: &[u8], format: u32) -> Result<(), WinPlatformError> {
    let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, payload.len().max(1)) }
        .map_err(|err| WinPlatformError::PlatformCallFailed(format!("GlobalAlloc: {err}")))?;
    let mut mem_guard = GlobalMemGuard::new(hglobal);

    {
        let mut locked = GlobalLockGuard::lock(hglobal).ok_or_else(|| {
            WinPlatformError::PlatformCallFailed("GlobalLock returned null".to_owned())
        })?;
        unsafe {
            core::ptr::copy_nonoverlapping(payload.as_ptr(), locked.as_mut_ptr(), payload.len());
        }
    }

    unsafe { SetClipboardData(format, Some(HANDLE(hglobal.0))) }
        .map_err(|err| WinPlatformError::PlatformCallFailed(format!("SetClipboardData: {err}")))?;
    mem_guard.disarm();
    Ok(())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_self_write_does_not_record_external_sequence_number() {
        let external_seq = 98_765_432;
        LAST_SELF_SEQ_A.store(0, Ordering::SeqCst);
        LAST_SELF_SEQ_B.store(0, Ordering::SeqCst);
        LAST_SELF_WRITE_MS.store(0, Ordering::SeqCst);

        let res = with_self_write_guard(
            || Err(WinPlatformError::PlatformCallFailed("busy".to_owned())),
            || external_seq,
        );
        assert!(res.is_err());
        assert!(!SELF_WRITE_ACTIVE.load(Ordering::SeqCst));
        assert!(
            !is_self_clipboard_write(external_seq),
            "failed self-write must never suppress an external app's clipboard sequence"
        );
    }

    #[test]
    fn panic_inside_self_write_resets_active_flag() {
        let panicked = std::panic::catch_unwind(|| {
            let _ =
                with_self_write_guard(|| -> Result<(), WinPlatformError> { panic!("boom") }, || 1);
        });
        assert!(panicked.is_err());
        assert!(
            !SELF_WRITE_ACTIVE.load(Ordering::SeqCst),
            "RAII guard must reset SELF_WRITE_ACTIVE after panic"
        );
    }
}
