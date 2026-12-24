use std::sync::mpsc as std_mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use core_state::{ShortcutId, ShortcutsConfig};
use tokio::sync::mpsc;

use crate::WinPlatformError;
pub use crate::hotkey_keys::HotkeySpec;
use crate::hotkey_keys::resolve_all_specs;

#[cfg(target_os = "windows")]
use crate::hotkey_keys::{
    MOD_ALT_BITS, MOD_CONTROL_BITS, MOD_NOREPEAT_BITS, MOD_SHIFT_BITS, MOD_WIN_BITS, VK_OEM_5_BITS,
    VK_SPACE_BITS, VK_T_BITS,
};

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{LPARAM, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::System::Threading::GetCurrentThreadId;
#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey, VK_OEM_5, VK_SPACE, VK_T,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY, WM_QUIT,
    WM_USER,
};

const LAUNCHER_HOTKEY_ID: i32 = 0x574E_0001;
const SIDEBAR_HOTKEY_ID: i32 = 0x574E_0002;
const PIN_HOTKEY_ID: i32 = 0x574E_0003;
const HOTKEY_IDS: [i32; 3] = [LAUNCHER_HOTKEY_ID, SIDEBAR_HOTKEY_ID, PIN_HOTKEY_ID];

const APPLY_REPLY_TIMEOUT: Duration = Duration::from_secs(2);

#[cfg(target_os = "windows")]
const WM_HOTKEY_CONTROL: u32 = WM_APP + 1;

/// Events emitted by the Win32 global hotkey listener thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    ToggleLauncher,
    ToggleSidebar,
    TogglePinWindow,
}

/// Enablement mask controlling which global hotkeys stay registered at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyBindings {
    pub launcher: bool,
    pub sidebar: bool,
    pub pin_window: bool,
}

impl Default for HotkeyBindings {
    fn default() -> Self {
        Self {
            launcher: true,
            sidebar: true,
            pin_window: true,
        }
    }
}

impl HotkeyBindings {
    const fn to_array(self) -> [bool; 3] {
        [self.launcher, self.sidebar, self.pin_window]
    }
}

enum HotkeyControl {
    SyncBindings(HotkeyBindings),
    Suspend,
    Resume,
    ApplyAll {
        shortcuts: ShortcutsConfig,
        reply: std_mpsc::SyncSender<Result<(), String>>,
    },
}

/// RAII handle keeping the Win32 `RegisterHotKey` message thread alive until dropped.
pub struct GlobalHotkeyHandle {
    #[cfg(target_os = "windows")]
    thread_id: u32,
    control_tx: std_mpsc::Sender<HotkeyControl>,
    join_handle: Option<JoinHandle<()>>,
}

impl GlobalHotkeyHandle {
    /// Dynamically registers or unregisters hotkeys based on feature toggles.
    pub fn sync_bindings(&self, bindings: HotkeyBindings) {
        self.send_control(HotkeyControl::SyncBindings(bindings));
    }

    /// Temporarily unregisters all global hotkeys while recording a new shortcut.
    pub fn suspend(&self) {
        self.send_control(HotkeyControl::Suspend);
    }

    /// Re-registers enabled global hotkeys using the latest valid shortcuts and feature mask.
    pub fn resume(&self) {
        self.send_control(HotkeyControl::Resume);
    }

    /// Atomically applies new shortcuts on the hotkey thread, rolling back on any OS conflict.
    pub fn apply_shortcuts(&self, shortcuts: ShortcutsConfig) -> Result<(), String> {
        let (reply_tx, reply_rx) = std_mpsc::sync_channel(1);
        self.send_control(HotkeyControl::ApplyAll {
            shortcuts,
            reply: reply_tx,
        });
        reply_rx
            .recv_timeout(APPLY_REPLY_TIMEOUT)
            .map_err(|_| "热键线程响应超时，请稍后重试".to_owned())?
    }

    fn send_control(&self, cmd: HotkeyControl) {
        let _ = self.control_tx.send(cmd);
        #[cfg(target_os = "windows")]
        if self.thread_id != 0 {
            let _ = unsafe {
                PostThreadMessageW(self.thread_id, WM_HOTKEY_CONTROL, WPARAM(0), LPARAM(0))
            };
        }
    }
}

impl Drop for GlobalHotkeyHandle {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        if self.thread_id != 0 {
            let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

/// Async receiver yielding [`HotkeyEvent`]s emitted by the global hotkey thread.
pub struct HotkeyReceiver(mpsc::UnboundedReceiver<HotkeyEvent>);

impl HotkeyReceiver {
    /// Awaits the next global hotkey trigger, or `None` once unregistered.
    pub async fn recv(&mut self) -> Option<HotkeyEvent> {
        self.0.recv().await
    }
}

/// Registers default global hotkeys (`Alt+Space`, `Alt+\`, `Win+Ctrl+T`).
#[allow(dead_code)]
pub fn register_global_hotkeys() -> Result<(GlobalHotkeyHandle, HotkeyReceiver), WinPlatformError> {
    register_global_hotkeys_with(HotkeyBindings::default())
}

/// Starts the global hotkey thread using the given [`HotkeyBindings`] and default shortcuts.
pub fn register_global_hotkeys_with(
    initial: HotkeyBindings,
) -> Result<(GlobalHotkeyHandle, HotkeyReceiver), WinPlatformError> {
    register_global_hotkeys_with_shortcuts(initial, ShortcutsConfig::default())
}

/// Starts the global hotkey thread with initial [`HotkeyBindings`] and [`ShortcutsConfig`].
pub fn register_global_hotkeys_with_shortcuts(
    initial_bindings: HotkeyBindings,
    initial_shortcuts: ShortcutsConfig,
) -> Result<(GlobalHotkeyHandle, HotkeyReceiver), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        debug_assert_eq!(MOD_ALT_BITS, MOD_ALT.0);
        debug_assert_eq!(MOD_CONTROL_BITS, MOD_CONTROL.0);
        debug_assert_eq!(MOD_SHIFT_BITS, MOD_SHIFT.0);
        debug_assert_eq!(MOD_WIN_BITS, MOD_WIN.0);
        debug_assert_eq!(MOD_NOREPEAT_BITS, MOD_NOREPEAT.0);
        debug_assert_eq!(VK_SPACE_BITS, u32::from(VK_SPACE.0));
        debug_assert_eq!(VK_OEM_5_BITS, u32::from(VK_OEM_5.0));
        debug_assert_eq!(VK_T_BITS, u32::from(VK_T.0));

        let (control_tx, control_rx) = std_mpsc::channel();
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let (init_tx, init_rx) = std_mpsc::sync_channel::<Result<u32, WinPlatformError>>(1);

        let join_handle = thread::Builder::new()
            .name("winnotch-hotkey".to_owned())
            .spawn(move || {
                run_hotkey_thread(
                    initial_bindings,
                    initial_shortcuts,
                    control_rx,
                    init_tx,
                    event_tx,
                );
            })
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;

        let thread_id = init_rx
            .recv()
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))??;

        Ok((
            GlobalHotkeyHandle {
                thread_id,
                control_tx,
                join_handle: Some(join_handle),
            },
            HotkeyReceiver(event_rx),
        ))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (initial_bindings, initial_shortcuts);
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
fn run_hotkey_thread(
    mut current_bindings: HotkeyBindings,
    initial_shortcuts: ShortcutsConfig,
    control_rx: std_mpsc::Receiver<HotkeyControl>,
    init_tx: std_mpsc::SyncSender<Result<u32, WinPlatformError>>,
    event_tx: mpsc::UnboundedSender<HotkeyEvent>,
) {
    let tid = unsafe { GetCurrentThreadId() };
    let mut msg = MSG::default();
    // Ensure the OS creates this thread's message queue before callers can post control messages.
    unsafe {
        let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
    }

    let mut current_specs = resolve_all_specs(&initial_shortcuts).unwrap_or([
        HotkeySpec::alt_space(),
        HotkeySpec::alt_backslash(),
        HotkeySpec::win_ctrl_t(),
    ]);
    let mut registered = [false; 3];
    let mut suspended = false;

    reconcile_all(&current_specs, current_bindings, &mut registered);
    let _ = init_tx.send(Ok(tid));

    loop {
        let status = unsafe { GetMessageW(&mut msg, None, 0, 0) }.0;
        if status <= 0 {
            break;
        }
        match msg.message {
            WM_HOTKEY_CONTROL => {
                while let Ok(cmd) = control_rx.try_recv() {
                    match cmd {
                        HotkeyControl::SyncBindings(next) => {
                            current_bindings = next;
                            if !suspended {
                                reconcile_all(&current_specs, current_bindings, &mut registered);
                            }
                        }
                        HotkeyControl::Suspend => {
                            suspended = true;
                            unregister_all(&mut registered);
                        }
                        HotkeyControl::Resume => {
                            suspended = false;
                            reconcile_all(&current_specs, current_bindings, &mut registered);
                        }
                        HotkeyControl::ApplyAll { shortcuts, reply } => {
                            let res = apply_all_with_rollback(
                                &shortcuts,
                                current_bindings,
                                &mut current_specs,
                                &mut registered,
                                &mut suspended,
                            );
                            let _ = reply.send(res);
                        }
                    }
                }
            }
            WM_HOTKEY => match msg.wParam.0 as i32 {
                LAUNCHER_HOTKEY_ID => {
                    let _ = event_tx.send(HotkeyEvent::ToggleLauncher);
                }
                SIDEBAR_HOTKEY_ID => {
                    let _ = event_tx.send(HotkeyEvent::ToggleSidebar);
                }
                PIN_HOTKEY_ID => {
                    let _ = event_tx.send(HotkeyEvent::TogglePinWindow);
                }
                _ => {}
            },
            _ => {}
        }
    }

    unregister_all(&mut registered);
}

#[cfg(target_os = "windows")]
fn apply_all_with_rollback(
    shortcuts: &ShortcutsConfig,
    bindings: HotkeyBindings,
    current_specs: &mut [HotkeySpec; 3],
    registered: &mut [bool; 3],
    suspended: &mut bool,
) -> Result<(), String> {
    let new_specs = resolve_all_specs(shortcuts)?;
    let old_specs = *current_specs;
    let want = bindings.to_array();

    unregister_all(registered);
    for idx in 0..3 {
        if !want[idx] {
            continue;
        }
        if register_one(
            HOTKEY_IDS[idx],
            new_specs[idx],
            ShortcutId::ALL[idx].label(),
        ) {
            registered[idx] = true;
        } else {
            unregister_all(registered);
            *suspended = false;
            reconcile_all(&old_specs, bindings, registered);
            return Err(format!(
                "「{}」({}) 已被其他程序占用，已保留原绑定",
                ShortcutId::ALL[idx].label(),
                shortcuts.display(ShortcutId::ALL[idx])
            ));
        }
    }

    *current_specs = new_specs;
    *suspended = false;
    Ok(())
}

#[cfg(target_os = "windows")]
fn reconcile_all(specs: &[HotkeySpec; 3], bindings: HotkeyBindings, registered: &mut [bool; 3]) {
    let want = bindings.to_array();
    for idx in 0..3 {
        let label = ShortcutId::ALL[idx].label();
        if want[idx] && !registered[idx] {
            if register_one(HOTKEY_IDS[idx], specs[idx], label) {
                registered[idx] = true;
            }
        } else if !want[idx] && registered[idx] {
            let _ = unsafe { UnregisterHotKey(None, HOTKEY_IDS[idx]) };
            registered[idx] = false;
            tracing::debug!(hotkey = label, "[hotkey] unregistered");
        }
    }
}

#[cfg(target_os = "windows")]
fn unregister_all(registered: &mut [bool; 3]) {
    for idx in 0..3 {
        if registered[idx] {
            let _ = unsafe { UnregisterHotKey(None, HOTKEY_IDS[idx]) };
            registered[idx] = false;
        }
    }
}

#[cfg(target_os = "windows")]
fn register_one(id: i32, spec: HotkeySpec, label: &'static str) -> bool {
    let ok = unsafe {
        RegisterHotKey(
            None,
            id,
            HOT_KEY_MODIFIERS(spec.modifiers),
            spec.virtual_key,
        )
    }
    .is_ok();
    if ok {
        tracing::debug!(hotkey = label, "[hotkey] registered");
    } else {
        tracing::warn!(
            hotkey = label,
            "[hotkey] RegisterHotKey failed (may be occupied by system or another app)"
        );
    }
    ok
}
