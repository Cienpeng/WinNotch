use std::sync::mpsc as std_mpsc;
use std::thread::{self, JoinHandle};

use tokio::sync::oneshot;

use crate::WinPlatformError;
use crate::everything_proto::EverythingStatus;

#[cfg(target_os = "windows")]
use std::cell::RefCell;
#[cfg(target_os = "windows")]
use std::time::{Duration, Instant};
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
#[cfg(target_os = "windows")]
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    FindWindowW, HWND_MESSAGE, IsWindow, MSG, MSGFLT_ALLOW, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, QS_ALLINPUT, RegisterClassExW,
    SMTO_ABORTIFHUNG, SendMessageTimeoutW, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_COPYDATA, WNDCLASSEXW,
};
#[cfg(target_os = "windows")]
use windows::core::{PCWSTR, w};

#[cfg(target_os = "windows")]
use crate::everything_proto::{
    EVERYTHING_IPC_COPYDATA_QUERY2W, EverythingHit, encode_query2w, parse_everything_list2_meta,
};

use crate::everything_proto::MAX_IPC_RESULTS;

#[cfg(target_os = "windows")]
const IPC_TIMEOUT_MS: u32 = 200;
#[cfg(target_os = "windows")]
const REPLY_WAIT_MS: u64 = 300;

struct IpcRequest {
    query: String,
    offset: u32,
    max_results: u32,
    reply_tx: oneshot::Sender<EverythingStatus>,
}

/// Persistent background client maintaining a hidden `HWND_MESSAGE` receiver for Everything IPC.
#[derive(Clone)]
pub struct EverythingClient {
    tx: std_mpsc::Sender<IpcRequest>,
    _guard: std::sync::Arc<EverythingThreadGuard>,
}

struct EverythingThreadGuard {
    join_handle: Option<JoinHandle<()>>,
}

impl Drop for EverythingThreadGuard {
    fn drop(&mut self) {
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl EverythingClient {
    /// Starts the dedicated Everything IPC worker thread.
    pub fn start() -> Result<Self, WinPlatformError> {
        let (tx, rx) = std_mpsc::channel::<IpcRequest>();
        let join_handle = thread::Builder::new()
            .name("winnotch-everything-ipc".to_owned())
            .spawn(move || run_ipc_worker(rx))
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;

        Ok(Self {
            tx,
            _guard: std::sync::Arc::new(EverythingThreadGuard {
                join_handle: Some(join_handle),
            }),
        })
    }

    /// Dispatches an async Everything `QUERY2W` search starting at offset `0`.
    #[allow(dead_code)]
    pub fn search(&self, query: String, max_results: u32) -> oneshot::Receiver<EverythingStatus> {
        self.search_page(query, 0, max_results)
    }

    /// Dispatches a paginated async Everything `QUERY2W` search (`offset` + `max_results`).
    pub fn search_page(
        &self,
        query: String,
        offset: u32,
        max_results: u32,
    ) -> oneshot::Receiver<EverythingStatus> {
        let (reply_tx, reply_rx) = oneshot::channel();
        let req = IpcRequest {
            query,
            offset,
            max_results: max_results.clamp(1, MAX_IPC_RESULTS),
            reply_tx,
        };
        if let Err(err) = self.tx.send(req) {
            let _ = err.0.reply_tx.send(EverythingStatus::Unavailable);
        }
        reply_rx
    }
}

#[cfg(target_os = "windows")]
type PendingReplySlot = (usize, Option<(Vec<EverythingHit>, u32)>);

#[cfg(target_os = "windows")]
thread_local! {
    static PENDING_REPLY: RefCell<Option<PendingReplySlot>> = const { RefCell::new(None) };
}

#[cfg(target_os = "windows")]
fn run_ipc_worker(rx: std_mpsc::Receiver<IpcRequest>) {
    let Some(reply_hwnd) = create_message_window() else {
        tracing::warn!("[everything-ipc] failed to create HWND_MESSAGE reply window");
        while let Ok(req) = rx.recv() {
            let _ = req.reply_tx.send(EverythingStatus::Unavailable);
        }
        return;
    };
    tracing::debug!(
        reply_hwnd = reply_hwnd.0 as usize,
        "[everything-ipc] worker started with HWND_MESSAGE receiver"
    );

    let mut seq: u32 = 1;
    let mut cached_target: Option<HWND> = None;
    while let Ok(req) = rx.recv() {
        if req.reply_tx.is_closed() {
            continue;
        }
        let tag = seq;
        seq = seq.wrapping_add(1).max(1);
        let status = execute_query(
            reply_hwnd,
            &mut cached_target,
            tag,
            &req.query,
            req.offset,
            req.max_results,
        );
        let _ = req.reply_tx.send(status);
    }
    let _ = unsafe { DestroyWindow(reply_hwnd) };
}

#[cfg(target_os = "windows")]
fn execute_query(
    reply_hwnd: HWND,
    cached_target: &mut Option<HWND>,
    tag: u32,
    query: &str,
    offset: u32,
    max_results: u32,
) -> EverythingStatus {
    let target_hwnd = match *cached_target {
        Some(hwnd) if !hwnd.0.is_null() && unsafe { IsWindow(Some(hwnd)).as_bool() } => hwnd,
        _ => {
            *cached_target = find_everything_window();
            match *cached_target {
                Some(hwnd) => hwnd,
                None => return EverythingStatus::Unavailable,
            }
        }
    };
    let reply_hwnd_u32 = (reply_hwnd.0 as usize) as u32;
    let payload = encode_query2w(reply_hwnd_u32, tag, query, offset, max_results);
    let cds = COPYDATASTRUCT {
        dwData: EVERYTHING_IPC_COPYDATA_QUERY2W,
        cbData: payload.len() as u32,
        lpData: payload.as_ptr() as *mut core::ffi::c_void,
    };

    PENDING_REPLY.with(|cell| {
        *cell.borrow_mut() = Some((tag as usize, None));
    });

    let mut msg_result: usize = 0;
    let send_ok = unsafe {
        SendMessageTimeoutW(
            target_hwnd,
            WM_COPYDATA,
            WPARAM(reply_hwnd.0 as usize),
            LPARAM((&raw const cds) as isize),
            SMTO_ABORTIFHUNG,
            IPC_TIMEOUT_MS,
            Some(&mut msg_result),
        )
    };
    if send_ok.0 == 0 {
        let last_err = unsafe { GetLastError() }.0;
        tracing::warn!(
            send_ok = send_ok.0,
            msg_result,
            last_err,
            target_hwnd = target_hwnd.0 as usize,
            query,
            "[everything-ipc] SendMessageTimeoutW failed (last_err=5 means UIPI/admin mismatch)"
        );
        *cached_target = None;
        PENDING_REPLY.with(|cell| {
            *cell.borrow_mut() = None;
        });
        return EverythingStatus::Unavailable;
    }
    tracing::debug!(
        send_ok = send_ok.0,
        msg_result,
        tag,
        query,
        "[everything-ipc] SendMessageTimeoutW succeeded"
    );

    let deadline = Instant::now() + Duration::from_millis(REPLY_WAIT_MS);
    loop {
        let ready = PENDING_REPLY.with(|cell| {
            cell.borrow()
                .as_ref()
                .is_some_and(|(_, hits)| hits.is_some())
        });
        if ready {
            break;
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, Some(reply_hwnd), 0, 0, PM_REMOVE) }.as_bool() {
            let _ = unsafe { TranslateMessage(&msg) };
            unsafe { DispatchMessageW(&msg) };
        }
        let ready_after_drain = PENDING_REPLY.with(|cell| {
            cell.borrow()
                .as_ref()
                .is_some_and(|(_, hits)| hits.is_some())
        });
        if ready_after_drain {
            break;
        }
        let remaining_ms = deadline
            .saturating_duration_since(Instant::now())
            .as_millis()
            .min(u32::MAX as u128) as u32;
        if remaining_ms == 0 {
            break;
        }
        let _ = unsafe {
            MsgWaitForMultipleObjectsEx(None, remaining_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
        };
    }

    let reply = PENDING_REPLY.with(|cell| cell.borrow_mut().take().and_then(|(_, slot)| slot));
    match reply {
        Some((hits, total_count)) => EverythingStatus::Available { hits, total_count },
        None => {
            tracing::warn!(
                tag,
                query,
                offset,
                wait_ms = REPLY_WAIT_MS,
                "[everything-ipc] timed out waiting for WM_COPYDATA reply"
            );
            EverythingStatus::Unavailable
        }
    }
}

/// Returns `true` if Everything 1.4 or 1.5a notification window is currently reachable.
pub fn is_everything_running() -> bool {
    #[cfg(target_os = "windows")]
    {
        find_everything_window_quiet().is_some()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

#[cfg(target_os = "windows")]
fn find_everything_window_quiet() -> Option<HWND> {
    let v14 = unsafe { FindWindowW(w!("EVERYTHING_TASKBAR_NOTIFICATION"), PCWSTR::null()) };
    if let Ok(hwnd) = v14
        && !hwnd.0.is_null()
    {
        return Some(hwnd);
    }
    let v15 = unsafe { FindWindowW(w!("EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)"), PCWSTR::null()) };
    if let Ok(hwnd) = v15
        && !hwnd.0.is_null()
    {
        return Some(hwnd);
    }
    None
}

#[cfg(target_os = "windows")]
fn find_everything_window() -> Option<HWND> {
    let v14 = unsafe { FindWindowW(w!("EVERYTHING_TASKBAR_NOTIFICATION"), PCWSTR::null()) };
    if let Ok(hwnd) = v14
        && !hwnd.0.is_null()
    {
        tracing::debug!(
            class = "EVERYTHING_TASKBAR_NOTIFICATION",
            hwnd = hwnd.0 as usize,
            "[everything-ipc] found Everything window"
        );
        return Some(hwnd);
    }
    let v15 = unsafe { FindWindowW(w!("EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)"), PCWSTR::null()) };
    if let Ok(hwnd) = v15
        && !hwnd.0.is_null()
    {
        tracing::debug!(
            class = "EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)",
            hwnd = hwnd.0 as usize,
            "[everything-ipc] found Everything 1.5a window"
        );
        return Some(hwnd);
    }
    let last_err = unsafe { GetLastError() }.0;
    tracing::warn!(
        last_err,
        "[everything-ipc] FindWindowW did not locate Everything 1.4 or 1.5a notification window"
    );
    None
}

#[cfg(target_os = "windows")]
fn create_message_window() -> Option<HWND> {
    let hmodule = unsafe { GetModuleHandleW(None) }.ok()?;
    let hinstance = HINSTANCE(hmodule.0);
    let class_name = w!("WinNotchEverythingIpcClass");
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(everything_wnd_proc),
        hInstance: hinstance,
        lpszClassName: class_name,
        ..Default::default()
    };
    if unsafe { RegisterClassExW(&wc) } == 0 {
        let last = windows::core::Error::from_thread();
        if last.code() != ERROR_CLASS_ALREADY_EXISTS.into() {
            tracing::warn!(?last, "[everything-ipc] RegisterClassExW failed");
            return None;
        }
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("WinNotchEverythingIpc"),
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
    .ok()?;

    // Allow WM_COPYDATA responses across UIPI boundaries if Everything runs elevated.
    match unsafe { ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None) } {
        Ok(()) => tracing::debug!(
            hwnd = hwnd.0 as usize,
            "[everything-ipc] ChangeWindowMessageFilterEx allowed WM_COPYDATA"
        ),
        Err(err) => tracing::warn!(
            ?err,
            hwnd = hwnd.0 as usize,
            "[everything-ipc] ChangeWindowMessageFilterEx failed"
        ),
    }

    Some(hwnd)
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn everything_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_COPYDATA && lparam.0 != 0 {
        let cds = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
        let expected_tag = PENDING_REPLY.with(|cell| cell.borrow().as_ref().map(|(tag, _)| *tag));
        let matches_tag = expected_tag.is_some_and(|expected| cds.dwData == expected);
        tracing::debug!(
            dw_data = cds.dwData,
            cb_data = cds.cbData,
            ?expected_tag,
            matches_tag,
            "[everything-ipc] WM_COPYDATA received"
        );
        if matches_tag {
            let reply_data = if cds.cbData > 0 && !cds.lpData.is_null() {
                let bytes = unsafe {
                    core::slice::from_raw_parts(cds.lpData.cast::<u8>(), cds.cbData as usize)
                };
                match parse_everything_list2_meta(bytes) {
                    Some(parsed) => {
                        tracing::debug!(
                            totitems = parsed.totitems,
                            numitems = parsed.numitems,
                            request_flags = format_args!("{:#x}", parsed.request_flags),
                            parsed_hits = parsed.hits.len(),
                            "[everything-ipc] parsed LIST2 reply"
                        );
                        (parsed.hits, parsed.totitems)
                    }
                    None => {
                        tracing::warn!(
                            cb_data = cds.cbData,
                            "[everything-ipc] LIST2 reply buffer shorter than header"
                        );
                        (Vec::new(), 0)
                    }
                }
            } else {
                (Vec::new(), 0)
            };
            PENDING_REPLY.with(|cell| {
                if let Some((_, slot)) = cell.borrow_mut().as_mut() {
                    *slot = Some(reply_data);
                }
            });
            return LRESULT(1);
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(not(target_os = "windows"))]
fn run_ipc_worker(rx: std_mpsc::Receiver<IpcRequest>) {
    while let Ok(req) = rx.recv() {
        let _ = req.reply_tx.send(EverythingStatus::Unavailable);
    }
}
