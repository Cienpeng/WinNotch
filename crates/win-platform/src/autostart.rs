use std::path::Path;

use crate::WinPlatformError;
use crate::drag_out::clean_windows_path_str;

#[cfg(target_os = "windows")]
use crate::internal::to_wide_null;

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
#[cfg(target_os = "windows")]
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW,
};
#[cfg(target_os = "windows")]
use windows::core::w;

#[cfg(target_os = "windows")]
struct RegKeyGuard(HKEY);

#[cfg(target_os = "windows")]
impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

/// Formats an executable path as a quoted Windows `Run` command, stripping any `\\?\` prefix.
pub fn format_autostart_command(exe_path: &Path) -> String {
    let clean = clean_windows_path_str(exe_path);
    format!("\"{clean}\"")
}

/// Returns whether the `WinNotch` autostart entry exists and is non-empty under `HKCU\...\Run`.
pub fn is_autostart_enabled() -> Result<bool, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let mut hkey = HKEY::default();
        let open_status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
                Some(0),
                KEY_QUERY_VALUE,
                &mut hkey,
            )
        };
        if open_status == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if open_status != ERROR_SUCCESS {
            return Err(WinPlatformError::PlatformCallFailed(format!(
                "RegOpenKeyExW failed with code {}",
                open_status.0
            )));
        }
        let _guard = RegKeyGuard(hkey);

        let mut value_type = REG_VALUE_TYPE::default();
        let mut byte_len: u32 = 0;
        let query_status = unsafe {
            RegQueryValueExW(
                hkey,
                w!("WinNotch"),
                None,
                Some(&mut value_type),
                None,
                Some(&mut byte_len),
            )
        };
        if query_status == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if query_status != ERROR_SUCCESS {
            return Err(WinPlatformError::PlatformCallFailed(format!(
                "RegQueryValueExW failed with code {}",
                query_status.0
            )));
        }
        Ok(value_type == REG_SZ && byte_len > 2)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Creates or removes the `WinNotch` autostart entry under `HKCU\...\Run`.
pub fn set_autostart(enabled: bool) -> Result<(), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        if enabled {
            let exe = std::env::current_exe()
                .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
            let command = format_autostart_command(&exe);
            let wide = to_wide_null(&command);
            let byte_slice: &[u8] =
                unsafe { core::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };

            let mut hkey = HKEY::default();
            let create_status = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
                    Some(0),
                    None,
                    REG_OPTION_NON_VOLATILE,
                    KEY_SET_VALUE,
                    None,
                    &mut hkey,
                    None,
                )
            };
            if create_status != ERROR_SUCCESS {
                return Err(WinPlatformError::PlatformCallFailed(format!(
                    "RegCreateKeyExW failed with code {}",
                    create_status.0
                )));
            }
            let _guard = RegKeyGuard(hkey);

            let set_status =
                unsafe { RegSetValueExW(hkey, w!("WinNotch"), Some(0), REG_SZ, Some(byte_slice)) };
            if set_status != ERROR_SUCCESS {
                return Err(WinPlatformError::PlatformCallFailed(format!(
                    "RegSetValueExW failed with code {}",
                    set_status.0
                )));
            }
            Ok(())
        } else {
            let mut hkey = HKEY::default();
            let open_status = unsafe {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
                    Some(0),
                    KEY_SET_VALUE,
                    &mut hkey,
                )
            };
            if open_status == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            if open_status != ERROR_SUCCESS {
                return Err(WinPlatformError::PlatformCallFailed(format!(
                    "RegOpenKeyExW failed with code {}",
                    open_status.0
                )));
            }
            let _guard = RegKeyGuard(hkey);

            let del_status = unsafe { RegDeleteValueW(hkey, w!("WinNotch")) };
            if del_status == ERROR_FILE_NOT_FOUND || del_status == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(WinPlatformError::PlatformCallFailed(format!(
                    "RegDeleteValueW failed with code {}",
                    del_status.0
                )))
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = enabled;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(test)]
#[path = "../../../tests/win_platform/autostart_tests.rs"]
mod tests;
