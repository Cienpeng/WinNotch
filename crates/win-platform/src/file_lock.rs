use std::path::PathBuf;

use thiserror::Error;

/// Metadata for a process reported as holding a lock on one or more target files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockingProcess {
    pub pid: u32,
    pub name: String,
    pub is_critical: bool,
}

/// Errors returned when attempting to terminate a locking process.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TerminateError {
    #[error("access denied")]
    AccessDenied,
    #[error("protected system or self process")]
    ProtectedProcess,
    #[error("process not found")]
    NotFound,
    #[error("failed to terminate process: {0}")]
    Failed(String),
}

/// Returns `true` for PIDs that must never be terminated (`System Idle`, `System`, or self).
const fn is_protected_pid(pid: u32, current_pid: u32) -> bool {
    pid == 0 || pid == 4 || pid == current_pid
}

/// Detects processes holding handles to `file_paths` via Windows Restart Manager.
///
/// Always releases the Restart Manager session handle via an RAII guard on every exit path.
pub fn find_locking_processes(file_paths: &[PathBuf]) -> Result<Vec<LockingProcess>, String> {
    if file_paths.is_empty() {
        return Ok(Vec::new());
    }

    #[cfg(target_os = "windows")]
    {
        windows_impl::find_locking_processes_impl(file_paths)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = file_paths;
        Err("unsupported platform for Restart Manager".to_owned())
    }
}

/// Terminates a non-protected process by PID.
///
/// Hard-rejects `pid == 0`, `pid == 4`, and the current WinNotch process before calling Win32 APIs.
pub fn terminate_process(pid: u32) -> Result<(), TerminateError> {
    if is_protected_pid(pid, std::process::id()) {
        return Err(TerminateError::ProtectedProcess);
    }

    #[cfg(target_os = "windows")]
    {
        windows_impl::terminate_process_impl(pid)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = pid;
        Err(TerminateError::Failed(
            "unsupported platform for TerminateProcess".to_owned(),
        ))
    }
}

#[cfg(any(target_os = "windows", test))]
fn decode_rm_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&ch| ch == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_owned()
}

#[cfg(any(target_os = "windows", test))]
fn resolve_process_name(app_name: &[u16], service_name: &[u16], pid: u32) -> String {
    let primary = decode_rm_string(app_name);
    if !primary.is_empty() {
        return primary;
    }
    let secondary = decode_rm_string(service_name);
    if !secondary.is_empty() {
        return secondary;
    }
    format!("PID {pid}")
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use windows::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, ERROR_MORE_DATA, ERROR_SUCCESS,
        HANDLE,
    };
    use windows::Win32::System::RestartManager::{
        CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmCritical, RmEndSession, RmGetList,
        RmRegisterResources, RmStartSession,
    };
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    use windows::core::{HRESULT, PCWSTR, PWSTR};

    use super::{LockingProcess, TerminateError, is_protected_pid, resolve_process_name};
    use crate::drag_out::clean_windows_path_str;

    const MAX_RM_GET_LIST_RETRIES: usize = 4;

    struct RmSessionGuard(u32);

    impl Drop for RmSessionGuard {
        fn drop(&mut self) {
            let _ = unsafe { RmEndSession(self.0) };
        }
    }

    struct ProcessHandleGuard(HANDLE);

    impl Drop for ProcessHandleGuard {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        let mut wide: Vec<u16> = s.encode_utf16().collect();
        wide.push(0);
        wide
    }

    pub(super) fn find_locking_processes_impl(
        file_paths: &[PathBuf],
    ) -> Result<Vec<LockingProcess>, String> {
        let wide_paths: Vec<Vec<u16>> = file_paths
            .iter()
            .map(|p| clean_windows_path_str(p))
            .filter(|s| !s.trim().is_empty())
            .map(|s| to_wide_null(&s))
            .collect();
        if wide_paths.is_empty() {
            return Ok(Vec::new());
        }

        let mut session_handle: u32 = 0;
        let mut session_key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        let start_err = unsafe {
            RmStartSession(
                &mut session_handle,
                Some(0),
                PWSTR(session_key.as_mut_ptr()),
            )
        };
        if start_err != ERROR_SUCCESS {
            return Err(format!(
                "RmStartSession failed with Win32 error {}",
                start_err.0
            ));
        }
        let session = RmSessionGuard(session_handle);

        let path_ptrs: Vec<PCWSTR> = wide_paths.iter().map(|w| PCWSTR(w.as_ptr())).collect();
        let reg_err = unsafe { RmRegisterResources(session.0, Some(&path_ptrs), None, None) };
        if reg_err != ERROR_SUCCESS {
            return Err(format!(
                "RmRegisterResources failed with Win32 error {}",
                reg_err.0
            ));
        }

        let mut needed: u32 = 0;
        let mut count: u32 = 0;
        let mut reboot_reasons: u32 = 0;
        let mut buffer: Vec<RM_PROCESS_INFO> = Vec::new();
        let mut resolved = false;

        for _ in 0..MAX_RM_GET_LIST_RETRIES {
            let apps_ptr = if count == 0 {
                None
            } else {
                Some(buffer.as_mut_ptr())
            };
            let err = unsafe {
                RmGetList(
                    session.0,
                    &mut needed,
                    &mut count,
                    apps_ptr,
                    &mut reboot_reasons,
                )
            };
            if err == ERROR_SUCCESS {
                resolved = true;
                break;
            }
            if err == ERROR_MORE_DATA {
                let target_len = usize::try_from(needed).unwrap_or(usize::MAX).max(1);
                if target_len == usize::MAX {
                    return Err("RmGetList requested an unreasonable buffer size".to_owned());
                }
                buffer.clear();
                buffer.resize_with(target_len, RM_PROCESS_INFO::default);
                count = needed;
                continue;
            }
            return Err(format!("RmGetList failed with Win32 error {}", err.0));
        }

        if !resolved {
            return Err("RmGetList exceeded retry limit due to changing locks".to_owned());
        }

        let current_pid = std::process::id();
        let used = (count as usize).min(buffer.len());
        let mut results: Vec<LockingProcess> = Vec::with_capacity(used);
        let mut index_by_pid: HashMap<u32, usize> = HashMap::with_capacity(used);

        for info in &buffer[..used] {
            let pid = info.Process.dwProcessId;
            let is_critical =
                info.ApplicationType == RmCritical || is_protected_pid(pid, current_pid);
            if let Some(&existing_idx) = index_by_pid.get(&pid) {
                if let Some(existing) = results.get_mut(existing_idx) {
                    existing.is_critical |= is_critical;
                }
                continue;
            }
            let name = resolve_process_name(&info.strAppName, &info.strServiceShortName, pid);
            index_by_pid.insert(pid, results.len());
            results.push(LockingProcess {
                pid,
                name,
                is_critical,
            });
        }

        Ok(results)
    }

    pub(super) fn terminate_process_impl(pid: u32) -> Result<(), TerminateError> {
        let handle = match unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) } {
            Ok(h) => h,
            Err(err) => {
                let code = err.code();
                if code == HRESULT::from_win32(ERROR_ACCESS_DENIED.0) {
                    return Err(TerminateError::AccessDenied);
                }
                if code == HRESULT::from_win32(ERROR_INVALID_PARAMETER.0) {
                    return Err(TerminateError::NotFound);
                }
                return Err(TerminateError::Failed(err.to_string()));
            }
        };
        let guard = ProcessHandleGuard(handle);

        if let Err(err) = unsafe { TerminateProcess(guard.0, 1) } {
            if err.code() == HRESULT::from_win32(ERROR_ACCESS_DENIED.0) {
                return Err(TerminateError::AccessDenied);
            }
            return Err(TerminateError::Failed(err.to_string()));
        }

        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/win_platform/file_lock_tests.rs"]
mod tests;
