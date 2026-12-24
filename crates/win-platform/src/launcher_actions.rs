use std::path::Path;

use crate::WinPlatformError;
use crate::drag_out::clean_windows_path_str;

#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
#[cfg(target_os = "windows")]
use windows::Win32::System::Power::SetSuspendState;
#[cfg(target_os = "windows")]
use windows::Win32::System::Shutdown::LockWorkStation;
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::{SHERB_NOSOUND, SHEmptyRecycleBinW, ShellExecuteW};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
#[cfg(target_os = "windows")]
use windows::core::{PCWSTR, w};

/// Built-in Windows system commands executed on a detached background thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformSystemAction {
    LockScreen,
    Sleep,
    OpenSettings,
    OpenTaskManager,
    OpenTerminal,
    EmptyRecycleBin,
}

/// Launches a `.lnk`, executable, or document via `ShellExecuteW` on a detached background thread.
pub fn launch_path(path: &Path) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let clean = clean_windows_path_str(path);
        let parent = path
            .parent()
            .map(clean_windows_path_str)
            .filter(|s| !s.is_empty());
        std::thread::Builder::new()
            .name("win-launch-path".to_owned())
            .spawn(move || launch_path_bg(&clean, parent.as_deref()))
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Ensures `path` exists as a directory and opens it in File Explorer on a detached thread.
pub fn open_folder(path: &Path) -> Result<(), WinPlatformError> {
    if !path.exists() {
        std::fs::create_dir_all(path)
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
    }
    launch_path(path)
}

/// Executes a [`PlatformSystemAction`] on a detached background thread so GPUI never blocks or re-enters.
pub fn run_system_command(action: PlatformSystemAction) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        std::thread::Builder::new()
            .name("win-system-action".to_owned())
            .spawn(move || run_system_action_bg(action))
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = action;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
fn launch_path_bg(clean: &str, parent_dir: Option<&str>) {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
    let file_w = to_wide_null(clean);
    let dir_w = parent_dir.map(to_wide_null);
    let dir_ptr = dir_w
        .as_ref()
        .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    let res = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(file_w.as_ptr()),
            PCWSTR::null(),
            dir_ptr,
            SW_SHOWNORMAL,
        )
    };
    if res.0 as isize <= 32 {
        tracing::warn!(
            code = res.0 as isize,
            path = clean,
            "[launcher-actions] ShellExecuteW failed"
        );
    }
    if com_ok {
        unsafe { CoUninitialize() };
    }
}

#[cfg(target_os = "windows")]
fn run_system_action_bg(action: PlatformSystemAction) {
    match action {
        PlatformSystemAction::LockScreen => {
            if let Err(err) = unsafe { LockWorkStation() } {
                tracing::warn!(?err, "[launcher-actions] LockWorkStation failed");
            }
        }
        PlatformSystemAction::Sleep => {
            let ok = unsafe { SetSuspendState(false, false, false) };
            if !ok {
                tracing::warn!("[launcher-actions] SetSuspendState returned false");
            }
        }
        PlatformSystemAction::OpenSettings => {
            shell_open_str("ms-settings:");
        }
        PlatformSystemAction::OpenTaskManager => {
            shell_open_str("taskmgr.exe");
        }
        PlatformSystemAction::OpenTerminal => {
            if !try_shell_open_str("wt.exe") {
                shell_open_str("cmd.exe");
            }
        }
        PlatformSystemAction::EmptyRecycleBin => {
            let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
            let res = unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOSOUND) };
            if let Err(err) = res {
                tracing::debug!(?err, "[launcher-actions] SHEmptyRecycleBinW result");
            }
            if com_ok {
                unsafe { CoUninitialize() };
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn try_shell_open_str(target: &str) -> bool {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
    let target_w = to_wide_null(target);
    let res = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(target_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if com_ok {
        unsafe { CoUninitialize() };
    }
    res.0 as isize > 32
}

#[cfg(target_os = "windows")]
fn shell_open_str(target: &str) {
    if !try_shell_open_str(target) {
        tracing::warn!(target, "[launcher-actions] ShellExecuteW target failed");
    }
}

#[cfg(target_os = "windows")]
fn to_wide_null(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}
