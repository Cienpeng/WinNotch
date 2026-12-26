use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pin_window::{BorderStyle, PinError, PinToggleOutcome, PinWindowManager, PinnedWindowInfo};

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::System::Threading::GetCurrentThreadId;
#[cfg(target_os = "windows")]
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GetMessageW, MSG, OBJID_WINDOW,
    PM_NOREMOVE, PeekMessageW, PostThreadMessageW, TranslateMessage, WINEVENT_OUTOFCONTEXT, WM_APP,
    WM_QUIT, WM_USER,
};

use crate::WinPlatformError;

#[cfg(target_os = "windows")]
use super::border_overlay::BorderOverlay;
#[cfg(target_os = "windows")]
use super::win_ops::{
    query_window_visual_state, resolve_active_pinnable_window, set_window_topmost,
};

#[cfg(target_os = "windows")]
const WM_APP_COMMAND: u32 = WM_APP + 0x42;
const COMMAND_REPLY_TIMEOUT: Duration = Duration::from_secs(2);

enum TrackerCommand {
    ToggleForeground(mpsc::SyncSender<Result<PinToggleOutcome, PinError>>),
    UnpinAll(mpsc::SyncSender<usize>),
    Shutdown(mpsc::SyncSender<()>),
}

/// Cloneable handle to dispatch pin/unpin commands to the dedicated tracker thread.
#[derive(Clone)]
pub struct PinWindowHandle {
    #[cfg(target_os = "windows")]
    thread_id: u32,
    cmd_tx: mpsc::Sender<TrackerCommand>,
}

impl PinWindowHandle {
    /// Toggles Always-on-Top state for the current active foreground window.
    ///
    /// Intended for background threads; never invoke while holding a GPUI `App` borrow.
    pub fn toggle_foreground(&self) -> Result<PinToggleOutcome, PinError> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.send_cmd(TrackerCommand::ToggleForeground(reply_tx))?;
        reply_rx
            .recv_timeout(COMMAND_REPLY_TIMEOUT)
            .map_err(|_| PinError::ServiceUnavailable)?
    }

    /// Unpins all currently tracked windows and destroys their highlight border overlays.
    pub fn unpin_all(&self) -> Result<usize, PinError> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.send_cmd(TrackerCommand::UnpinAll(reply_tx))?;
        reply_rx
            .recv_timeout(COMMAND_REPLY_TIMEOUT)
            .map_err(|_| PinError::ServiceUnavailable)
    }

    fn send_cmd(&self, cmd: TrackerCommand) -> Result<(), PinError> {
        self.cmd_tx
            .send(cmd)
            .map_err(|_| PinError::ServiceUnavailable)?;
        #[cfg(target_os = "windows")]
        if self.thread_id != 0 {
            unsafe { PostThreadMessageW(self.thread_id, WM_APP_COMMAND, WPARAM(0), LPARAM(0)) }
                .map_err(|_| PinError::ServiceUnavailable)?;
        }
        Ok(())
    }
}

/// RAII guard keeping the `SetWinEventHook` tracker alive and restoring all windows on exit.
pub struct PinWindowGuard {
    #[cfg(target_os = "windows")]
    thread_id: u32,
    cmd_tx: mpsc::Sender<TrackerCommand>,
    join_handle: Option<JoinHandle<()>>,
}

impl PinWindowGuard {
    /// Destroys all border overlays, restores `HWND_NOTOPMOST` on pinned windows, and stops the thread.
    pub fn shutdown(&mut self) {
        if let Some(handle) = self.join_handle.take() {
            let (done_tx, done_rx) = mpsc::sync_channel(1);
            if self.cmd_tx.send(TrackerCommand::Shutdown(done_tx)).is_ok() {
                #[cfg(target_os = "windows")]
                if self.thread_id != 0 {
                    let _ = unsafe {
                        PostThreadMessageW(self.thread_id, WM_APP_COMMAND, WPARAM(0), LPARAM(0))
                    };
                }
                if done_rx.recv_timeout(COMMAND_REPLY_TIMEOUT).is_err() {
                    #[cfg(target_os = "windows")]
                    if self.thread_id != 0 {
                        let _ = unsafe {
                            PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0))
                        };
                    }
                }
            } else {
                #[cfg(target_os = "windows")]
                if self.thread_id != 0 {
                    let _ = unsafe {
                        PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0))
                    };
                }
            }
            let _ = handle.join();
        }
    }
}

impl Drop for PinWindowGuard {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Spawns the event-driven Win32 window-pinning tracker thread.
pub fn start_pin_window_service(
    style: BorderStyle,
) -> Result<(PinWindowGuard, PinWindowHandle), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<u32, WinPlatformError>>(1);
        let join_handle = thread::Builder::new()
            .name("winnotch-pin-tracker".to_owned())
            .spawn(move || run_tracker_thread(style, cmd_rx, init_tx))
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;

        let thread_id = init_rx
            .recv()
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))??;

        let handle = PinWindowHandle {
            thread_id,
            cmd_tx: cmd_tx.clone(),
        };
        let guard = PinWindowGuard {
            thread_id,
            cmd_tx,
            join_handle: Some(join_handle),
        };
        Ok((guard, handle))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = style;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
struct TrackerState {
    manager: PinWindowManager,
    overlays: HashMap<isize, BorderOverlay>,
    hooks: Vec<HWINEVENTHOOK>,
}

#[cfg(target_os = "windows")]
impl TrackerState {
    fn ensure_hooks_active(&mut self) {
        if !self.overlays.is_empty() && self.hooks.is_empty() {
            self.hooks = install_hooks();
        }
    }

    fn release_hooks_if_idle(&mut self) {
        if self.overlays.is_empty() && !self.hooks.is_empty() {
            unhook_all(&self.hooks);
            self.hooks.clear();
        }
    }

    fn unpin_all(&mut self) -> usize {
        let items = self.manager.clear_all();
        let count = items.len();
        self.overlays.clear();
        self.release_hooks_if_idle();
        for info in items {
            let _ = set_window_topmost(info.hwnd, false);
        }
        count
    }

    fn toggle_foreground(&mut self) -> Result<PinToggleOutcome, PinError> {
        let meta = resolve_active_pinnable_window()?;
        if self.manager.is_pinned(meta.hwnd) {
            set_window_topmost(meta.hwnd, false)?;
            self.overlays.remove(&meta.hwnd);
            self.release_hooks_if_idle();
            let title = self
                .manager
                .mark_unpinned(meta.hwnd)
                .map_or(meta.title, |info| info.title);
            return Ok(PinToggleOutcome::Unpinned {
                hwnd: meta.hwnd,
                title,
            });
        }

        // Apply topmost first; bail immediately on AccessDenied without creating a fake border.
        // If creating the border overlay fails afterward, roll back HWND_TOPMOST cleanly.
        set_window_topmost(meta.hwnd, true)?;
        let mut overlay = match BorderOverlay::create() {
            Ok(overlay) => overlay,
            Err(err) => {
                let _ = set_window_topmost(meta.hwnd, false);
                return Err(PinError::PlatformFailed(err.to_string()));
            }
        };
        let hwnd = HWND(meta.hwnd as *mut core::ffi::c_void);
        if let Some(visual) = query_window_visual_state(meta.hwnd) {
            overlay.sync(hwnd, &visual, self.manager.border_style());
        }
        let info = PinnedWindowInfo::new(
            meta.hwnd,
            meta.title,
            meta.class_name,
            meta.process_id,
            now_unix_ms(),
        );
        self.overlays.insert(meta.hwnd, overlay);
        self.manager.mark_pinned(info.clone());
        self.ensure_hooks_active();
        Ok(PinToggleOutcome::Pinned(info))
    }
}

#[cfg(target_os = "windows")]
thread_local! {
    static TRACKER_STATE: RefCell<Option<TrackerState>> = const { RefCell::new(None) };
}

#[cfg(target_os = "windows")]
fn run_tracker_thread(
    style: BorderStyle,
    cmd_rx: mpsc::Receiver<TrackerCommand>,
    init_tx: mpsc::SyncSender<Result<u32, WinPlatformError>>,
) {
    let tid = unsafe { GetCurrentThreadId() };
    let mut msg = MSG::default();
    // Ensure the OS creates this thread's message queue before callers can post commands.
    unsafe {
        let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
    }
    TRACKER_STATE.with(|cell| {
        *cell.borrow_mut() = Some(TrackerState {
            manager: PinWindowManager::new(style),
            overlays: HashMap::new(),
            hooks: Vec::new(),
        });
    });

    let _ = init_tx.send(Ok(tid));

    'pump: loop {
        let status = unsafe { GetMessageW(&mut msg, None, 0, 0) }.0;
        if status <= 0 {
            break;
        }
        if msg.message == WM_APP_COMMAND {
            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
                    TrackerCommand::ToggleForeground(reply) => {
                        let outcome = TRACKER_STATE.with(|cell| {
                            cell.borrow_mut()
                                .as_mut()
                                .ok_or(PinError::ServiceUnavailable)
                                .and_then(TrackerState::toggle_foreground)
                        });
                        let _ = reply.send(outcome);
                    }
                    TrackerCommand::UnpinAll(reply) => {
                        let count = TRACKER_STATE.with(|cell| {
                            cell.borrow_mut()
                                .as_mut()
                                .map_or(0, TrackerState::unpin_all)
                        });
                        let _ = reply.send(count);
                    }
                    TrackerCommand::Shutdown(done) => {
                        let _ = done.send(());
                        break 'pump;
                    }
                }
            }
        } else {
            let _ = unsafe { TranslateMessage(&msg) };
            unsafe { DispatchMessageW(&msg) };
        }
    }

    TRACKER_STATE.with(|cell| {
        if let Some(mut state) = cell.borrow_mut().take() {
            state.unpin_all();
            if !state.hooks.is_empty() {
                unhook_all(&state.hooks);
            }
        }
    });
}

#[cfg(target_os = "windows")]
fn install_hooks() -> Vec<HWINEVENTHOOK> {
    let ranges = [
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
        (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
        (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
    ];
    let mut hooks = Vec::with_capacity(ranges.len());
    for (min, max) in ranges {
        let hook = unsafe {
            SetWinEventHook(
                min,
                max,
                None,
                Some(win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if !hook.0.is_null() {
            hooks.push(hook);
        } else {
            tracing::warn!(min, max, "[pin-window] SetWinEventHook failed");
        }
    }
    hooks
}

#[cfg(target_os = "windows")]
fn unhook_all(hooks: &[HWINEVENTHOOK]) {
    for &hook in hooks {
        if !hook.0.is_null() {
            let _ = unsafe { UnhookWinEvent(hook) };
        }
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if id_object != OBJID_WINDOW.0 || id_child != 0 || hwnd.0.is_null() {
        return;
    }
    let hwnd_raw = hwnd.0 as isize;
    TRACKER_STATE.with(|cell| {
        let Ok(mut borrow) = cell.try_borrow_mut() else {
            return;
        };
        let Some(state) = borrow.as_mut() else {
            return;
        };
        if !state.manager.is_pinned(hwnd_raw) {
            return;
        }
        match event {
            EVENT_OBJECT_DESTROY => {
                state.manager.remove_destroyed(hwnd_raw);
                state.overlays.remove(&hwnd_raw);
                state.release_hooks_if_idle();
            }
            EVENT_SYSTEM_MINIMIZESTART | EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED => {
                if let Some(overlay) = state.overlays.get_mut(&hwnd_raw) {
                    overlay.hide();
                }
            }
            EVENT_OBJECT_LOCATIONCHANGE
            | EVENT_SYSTEM_MINIMIZEEND
            | EVENT_OBJECT_SHOW
            | EVENT_OBJECT_UNCLOAKED => match query_window_visual_state(hwnd_raw) {
                Some(visual) => {
                    let style = state.manager.border_style();
                    if let Some(overlay) = state.overlays.get_mut(&hwnd_raw) {
                        overlay.sync(hwnd, &visual, style);
                    }
                }
                None => {
                    state.manager.remove_destroyed(hwnd_raw);
                    state.overlays.remove(&hwnd_raw);
                    state.release_hooks_if_idle();
                }
            },
            _ => {}
        }
    });
}

#[cfg(target_os = "windows")]
fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}
