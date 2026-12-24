use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use tokio::sync::mpsc;

use crate::WinPlatformError;

#[cfg(target_os = "windows")]
use std::cell::RefCell;
#[cfg(target_os = "windows")]
use std::sync::mpsc as std_mpsc;
#[cfg(target_os = "windows")]
use std::thread;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
    RegisterClipboardFormatW, RemoveClipboardFormatListener,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
#[cfg(target_os = "windows")]
use windows::Win32::System::Ole::CF_HDROP;
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_MESSAGE,
    MSG, PostMessageW, PostQuitMessage, RegisterClassExW, TranslateMessage, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_CLIPBOARDUPDATE, WM_CLOSE, WM_DESTROY, WNDCLASSEXW,
};
#[cfg(target_os = "windows")]
use windows::core::w;

#[cfg(target_os = "windows")]
use crate::clipboard_read::{
    RawClipboardData, query_foreground_app_name, read_open_clipboard_payload,
    should_capture_open_clipboard,
};

/// Captured clipboard content payload produced by the Win32 clipboard watcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardPayload {
    Text(String),
    Image {
        png_bytes: Vec<u8>,
        width: u32,
        height: u32,
    },
    Dib(Vec<u8>),
}

/// Captured clipboard update paired with an optional best-effort source app name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardSnapshot {
    pub payload: ClipboardPayload,
    pub source_app: Option<String>,
}

const WATCHER_CHANNEL_CAPACITY: usize = 16;

/// Async receiver yielding deduplicated non-sensitive [`ClipboardSnapshot`] updates.
pub struct ClipboardWatcherReceiver(mpsc::Receiver<ClipboardSnapshot>);

impl ClipboardWatcherReceiver {
    /// Awaits the next captured clipboard snapshot, or `None` when the watcher shuts down.
    pub async fn recv(&mut self) -> Option<ClipboardSnapshot> {
        self.0.recv().await
    }
}

/// RAII guard keeping the hidden `HWND_MESSAGE` clipboard listener thread alive until dropped.
pub struct ClipboardWatcherGuard {
    #[cfg(target_os = "windows")]
    hwnd_raw: isize,
    enabled: Arc<AtomicBool>,
    join_handle: Option<JoinHandle<()>>,
}

impl ClipboardWatcherGuard {
    /// Dynamically pauses or resumes clipboard capture without tearing down the listener window.
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
    }
}

impl Drop for ClipboardWatcherGuard {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        if self.hwnd_raw != 0 {
            let hwnd = HWND(self.hwnd_raw as *mut core::ffi::c_void);
            let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

/// Starts a background message-only window (`AddClipboardFormatListener`) to observe clipboard updates.
pub fn start_clipboard_watcher()
-> Result<(ClipboardWatcherGuard, ClipboardWatcherReceiver), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let (tx, rx) = mpsc::channel(WATCHER_CHANNEL_CAPACITY);
        let (init_tx, init_rx) = std_mpsc::sync_channel::<Result<isize, WinPlatformError>>(1);
        let enabled = Arc::new(AtomicBool::new(true));
        let enabled_worker = Arc::clone(&enabled);
        let join_handle = thread::Builder::new()
            .name("winnotch-clipboard-watcher".to_owned())
            .spawn(move || run_watcher_thread(init_tx, tx, enabled_worker))
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;

        let hwnd_raw = init_rx
            .recv()
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))??;

        Ok((
            ClipboardWatcherGuard {
                hwnd_raw,
                enabled,
                join_handle: Some(join_handle),
            },
            ClipboardWatcherReceiver(rx),
        ))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
struct WatcherState {
    tx: mpsc::Sender<ClipboardSnapshot>,
    enabled: Arc<AtomicBool>,
    last_seq: u32,
    fmt_png: u32,
    fmt_exclude: u32,
    fmt_can_history: u32,
}

#[cfg(target_os = "windows")]
thread_local! {
    static WATCHER_STATE: RefCell<Option<WatcherState>> = const { RefCell::new(None) };
}

#[cfg(target_os = "windows")]
fn run_watcher_thread(
    init_tx: std_mpsc::SyncSender<Result<isize, WinPlatformError>>,
    tx: mpsc::Sender<ClipboardSnapshot>,
    enabled: Arc<AtomicBool>,
) {
    let hmodule = match unsafe { GetModuleHandleW(None) } {
        Ok(module) => module,
        Err(err) => {
            let _ = init_tx.send(Err(WinPlatformError::PlatformCallFailed(err.to_string())));
            return;
        }
    };
    let hinstance = HINSTANCE(hmodule.0);
    let class_name = w!("WinNotchClipboardWatcherClass");
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(clipboard_wnd_proc),
        hInstance: hinstance,
        lpszClassName: class_name,
        ..Default::default()
    };

    if unsafe { RegisterClassExW(&wc) } == 0 {
        let last = windows::core::Error::from_thread();
        if last.code() != ERROR_CLASS_ALREADY_EXISTS.into() {
            let _ = init_tx.send(Err(WinPlatformError::PlatformCallFailed(last.to_string())));
            return;
        }
    }

    let hwnd = match unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("WinNotchClipboardWatcher"),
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
    } {
        Ok(hwnd) => hwnd,
        Err(err) => {
            let _ = init_tx.send(Err(WinPlatformError::PlatformCallFailed(err.to_string())));
            return;
        }
    };

    if let Err(err) = unsafe { AddClipboardFormatListener(hwnd) } {
        let _ = unsafe { DestroyWindow(hwnd) };
        let _ = init_tx.send(Err(WinPlatformError::PlatformCallFailed(format!(
            "AddClipboardFormatListener failed: {err}"
        ))));
        return;
    }

    let initial_seq = unsafe { GetClipboardSequenceNumber() };
    WATCHER_STATE.with(|cell| {
        *cell.borrow_mut() = Some(WatcherState {
            tx,
            enabled,
            last_seq: initial_seq,
            fmt_png: unsafe { RegisterClipboardFormatW(w!("PNG")) },
            fmt_exclude: unsafe {
                RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"))
            },
            fmt_can_history: unsafe {
                RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"))
            },
        });
    });

    tracing::info!(
        hwnd = hwnd.0 as isize,
        "[clipboard-watcher] started HWND_MESSAGE listener"
    );
    let _ = init_tx.send(Ok(hwnd.0 as isize));

    let mut msg = MSG::default();
    loop {
        let status = unsafe { GetMessageW(&mut msg, None, 0, 0) }.0;
        if status <= 0 {
            break;
        }
        let _ = unsafe { TranslateMessage(&msg) };
        unsafe { DispatchMessageW(&msg) };
    }

    WATCHER_STATE.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn clipboard_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLIPBOARDUPDATE => {
            handle_clipboard_update();
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = unsafe { RemoveClipboardFormatListener(hwnd) };
            WATCHER_STATE.with(|cell| {
                *cell.borrow_mut() = None;
            });
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(target_os = "windows")]
fn handle_clipboard_update() {
    let snapshot_params = WATCHER_STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let state = guard.as_mut()?;
        let seq = unsafe { GetClipboardSequenceNumber() };
        if seq != 0 && seq == state.last_seq {
            return None;
        }
        state.last_seq = seq;

        if !state.enabled.load(Ordering::Acquire) {
            return None;
        }

        if crate::clipboard_io::is_self_clipboard_write(seq) {
            tracing::debug!(seq, "[clipboard-watcher] ignoring self-initiated writeback");
            return None;
        }
        Some((
            state.tx.clone(),
            state.fmt_png,
            state.fmt_exclude,
            state.fmt_can_history,
        ))
    });

    let Some((tx, fmt_png, fmt_exclude, fmt_can_history)) = snapshot_params else {
        return;
    };

    if fmt_exclude != 0 && unsafe { IsClipboardFormatAvailable(fmt_exclude) }.is_ok() {
        tracing::debug!("[clipboard-watcher] skipped sensitive clipboard item");
        return;
    }
    if unsafe { IsClipboardFormatAvailable(u32::from(CF_HDROP.0)) }.is_ok() {
        return;
    }

    let raw = {
        let Ok(_clipboard) = crate::clipboard_io::open_clipboard_with_retry(3, 15) else {
            return;
        };
        if !should_capture_open_clipboard(fmt_exclude, fmt_can_history) {
            return;
        }
        read_open_clipboard_payload(fmt_png)
    };

    let Some(raw) = raw else {
        return;
    };
    let payload = match raw {
        RawClipboardData::Text(text) => ClipboardPayload::Text(text),
        RawClipboardData::Png(png_bytes) => {
            let Some((width, height)) = crate::dib_png::png_dimensions(&png_bytes) else {
                return;
            };
            ClipboardPayload::Image {
                png_bytes,
                width,
                height,
            }
        }
        RawClipboardData::Dib(dib_bytes) => ClipboardPayload::Dib(dib_bytes),
    };

    let source_app = query_foreground_app_name();
    let _ = tx.try_send(ClipboardSnapshot {
        payload,
        source_app,
    });
}
