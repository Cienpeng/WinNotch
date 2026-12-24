use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::oneshot;

use crate::WinPlatformError;

#[cfg(target_os = "windows")]
use std::time::Duration;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
#[cfg(target_os = "windows")]
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
};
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
pub(crate) struct ClipboardLockGuard;

#[cfg(target_os = "windows")]
impl Drop for ClipboardLockGuard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

#[cfg(target_os = "windows")]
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

    with_self_write_guard(|| {
        let _clipboard = open_clipboard_with_retry(3, 20)?;
        unsafe { EmptyClipboard() }.map_err(|err| {
            WinPlatformError::PlatformCallFailed(format!("EmptyClipboard: {err}"))
        })?;
        set_clipboard_bytes(&utf16_bytes, u32::from(CF_UNICODETEXT.0))?;
        LAST_SELF_SEQ_A.store(unsafe { GetClipboardSequenceNumber() }, Ordering::SeqCst);
        Ok(())
    })
}

#[cfg(target_os = "windows")]
fn write_image_on_bg_thread(png_bytes: &[u8]) -> Result<(), WinPlatformError> {
    let dib_bytes = crate::dib_png::png_to_dib(png_bytes)?;
    let png_fmt = unsafe { RegisterClipboardFormatW(w!("PNG")) };

    with_self_write_guard(|| {
        let _clipboard = open_clipboard_with_retry(3, 20)?;
        unsafe { EmptyClipboard() }.map_err(|err| {
            WinPlatformError::PlatformCallFailed(format!("EmptyClipboard: {err}"))
        })?;
        if png_fmt != 0 {
            set_clipboard_bytes(png_bytes, png_fmt)?;
        }
        set_clipboard_bytes(&dib_bytes, u32::from(CF_DIB.0))?;
        drop(dib_bytes);
        LAST_SELF_SEQ_A.store(unsafe { GetClipboardSequenceNumber() }, Ordering::SeqCst);
        Ok(())
    })
}

#[cfg(target_os = "windows")]
fn with_self_write_guard<F>(f: F) -> Result<(), WinPlatformError>
where
    F: FnOnce() -> Result<(), WinPlatformError>,
{
    let lock = CLIPBOARD_WRITE_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock.lock().map_err(|_| {
        WinPlatformError::PlatformCallFailed("clipboard write lock poisoned".into())
    })?;
    SELF_WRITE_ACTIVE.store(true, Ordering::SeqCst);
    let result = f();
    LAST_SELF_SEQ_B.store(unsafe { GetClipboardSequenceNumber() }, Ordering::SeqCst);
    LAST_SELF_WRITE_MS.store(now_ms(), Ordering::SeqCst);
    SELF_WRITE_ACTIVE.store(false, Ordering::SeqCst);
    result
}

#[cfg(target_os = "windows")]
fn set_clipboard_bytes(payload: &[u8], format: u32) -> Result<(), WinPlatformError> {
    let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, payload.len().max(1)) }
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

    unsafe { SetClipboardData(format, Some(HANDLE(hglobal.0))) }
        .map_err(|err| WinPlatformError::PlatformCallFailed(format!("SetClipboardData: {err}")))?;
    mem_guard.disarm();
    Ok(())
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

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}
