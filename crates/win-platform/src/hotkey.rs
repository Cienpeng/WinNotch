use std::sync::mpsc as std_mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use core_state::{FeatureToggles, ShortcutId, ShortcutsConfig, SidebarTab};
use tokio::sync::mpsc;

use crate::WinPlatformError;
pub use crate::hotkey_keys::HotkeySpec;
#[cfg(target_os = "windows")]
use crate::hotkey_keys::{resolve_all_specs, resolve_startup_specs};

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
const SIDEBAR_BLACKHOLE_HOTKEY_ID: i32 = 0x574E_0004;
const SIDEBAR_CLIPBOARD_HOTKEY_ID: i32 = 0x574E_0005;
const SIDEBAR_STICKY_NOTE_HOTKEY_ID: i32 = 0x574E_0006;
const SIDEBAR_FILE_LOCK_HOTKEY_ID: i32 = 0x574E_0007;
const SIDEBAR_STICKER_BOARD_HOTKEY_ID: i32 = 0x574E_0008;
const HOTKEY_IDS: [i32; ShortcutId::COUNT] = [
    LAUNCHER_HOTKEY_ID,
    SIDEBAR_HOTKEY_ID,
    PIN_HOTKEY_ID,
    SIDEBAR_BLACKHOLE_HOTKEY_ID,
    SIDEBAR_CLIPBOARD_HOTKEY_ID,
    SIDEBAR_STICKY_NOTE_HOTKEY_ID,
    SIDEBAR_FILE_LOCK_HOTKEY_ID,
    SIDEBAR_STICKER_BOARD_HOTKEY_ID,
];

const APPLY_REPLY_TIMEOUT: Duration = Duration::from_secs(2);

#[cfg(target_os = "windows")]
const WM_HOTKEY_CONTROL: u32 = WM_APP + 1;

/// Events emitted by the Win32 global hotkey listener thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    ToggleLauncher,
    ToggleSidebar,
    TogglePinWindow,
    ToggleSidebarTab(SidebarTab),
}

/// Enablement mask controlling which global hotkeys stay registered at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyBindings {
    pub launcher: bool,
    pub sidebar: bool,
    pub pin_window: bool,
    pub sidebar_blackhole: bool,
    pub sidebar_clipboard: bool,
    pub sidebar_sticky_note: bool,
    pub sidebar_file_lock: bool,
    pub sidebar_sticker_board: bool,
}

impl Default for HotkeyBindings {
    fn default() -> Self {
        Self {
            launcher: true,
            sidebar: true,
            pin_window: true,
            sidebar_blackhole: true,
            sidebar_clipboard: true,
            sidebar_sticky_note: true,
            sidebar_file_lock: true,
            sidebar_sticker_board: true,
        }
    }
}

impl HotkeyBindings {
    /// Derives the active global hotkey enablement mask from [`FeatureToggles`].
    pub const fn from_features(features: &FeatureToggles) -> Self {
        Self {
            launcher: ShortcutId::Launcher.is_enabled_under(features),
            sidebar: ShortcutId::Sidebar.is_enabled_under(features),
            pin_window: ShortcutId::PinWindow.is_enabled_under(features),
            sidebar_blackhole: ShortcutId::SidebarBlackhole.is_enabled_under(features),
            sidebar_clipboard: ShortcutId::SidebarClipboard.is_enabled_under(features),
            sidebar_sticky_note: ShortcutId::SidebarStickyNote.is_enabled_under(features),
            sidebar_file_lock: ShortcutId::SidebarFileLock.is_enabled_under(features),
            sidebar_sticker_board: ShortcutId::SidebarStickerBoard.is_enabled_under(features),
        }
    }

    const fn to_array(self) -> [bool; ShortcutId::COUNT] {
        [
            self.launcher,
            self.sidebar,
            self.pin_window,
            self.sidebar_blackhole,
            self.sidebar_clipboard,
            self.sidebar_sticky_note,
            self.sidebar_file_lock,
            self.sidebar_sticker_board,
        ]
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

    let mut current_specs = resolve_startup_specs(&initial_shortcuts);
    let mut registered = [false; ShortcutId::COUNT];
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
                SIDEBAR_BLACKHOLE_HOTKEY_ID => {
                    let _ = event_tx.send(HotkeyEvent::ToggleSidebarTab(SidebarTab::Blackhole));
                }
                SIDEBAR_CLIPBOARD_HOTKEY_ID => {
                    let _ = event_tx.send(HotkeyEvent::ToggleSidebarTab(SidebarTab::Clipboard));
                }
                SIDEBAR_STICKY_NOTE_HOTKEY_ID => {
                    let _ = event_tx.send(HotkeyEvent::ToggleSidebarTab(SidebarTab::StickyNote));
                }
                SIDEBAR_FILE_LOCK_HOTKEY_ID => {
                    let _ = event_tx.send(HotkeyEvent::ToggleSidebarTab(SidebarTab::FileLock));
                }
                SIDEBAR_STICKER_BOARD_HOTKEY_ID => {
                    let _ = event_tx.send(HotkeyEvent::ToggleSidebarTab(SidebarTab::StickerBoard));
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
    current_specs: &mut [Option<HotkeySpec>; ShortcutId::COUNT],
    registered: &mut [bool; ShortcutId::COUNT],
    suspended: &mut bool,
) -> Result<(), String> {
    let new_specs = resolve_all_specs(shortcuts)?;
    let old_specs = *current_specs;
    let want = bindings.to_array();

    unregister_all(registered);
    for idx in 0..ShortcutId::COUNT {
        if !want[idx] {
            continue;
        }
        let Some(spec) = new_specs[idx] else {
            continue;
        };
        if register_one(HOTKEY_IDS[idx], spec, ShortcutId::ALL[idx].label()) {
            registered[idx] = true;
        } else if new_specs[idx] != old_specs[idx] {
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
fn reconcile_all(
    specs: &[Option<HotkeySpec>; ShortcutId::COUNT],
    bindings: HotkeyBindings,
    registered: &mut [bool; ShortcutId::COUNT],
) {
    let want = bindings.to_array();
    for idx in 0..ShortcutId::COUNT {
        let label = ShortcutId::ALL[idx].label();
        let active_spec = if want[idx] { specs[idx] } else { None };
        if let Some(spec) = active_spec {
            if !registered[idx] && register_one(HOTKEY_IDS[idx], spec, label) {
                registered[idx] = true;
            }
        } else if registered[idx] {
            let _ = unsafe { UnregisterHotKey(None, HOTKEY_IDS[idx]) };
            registered[idx] = false;
            tracing::debug!(hotkey = label, "[hotkey] unregistered");
        }
    }
}

#[cfg(target_os = "windows")]
fn unregister_all(registered: &mut [bool; ShortcutId::COUNT]) {
    for idx in 0..ShortcutId::COUNT {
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
