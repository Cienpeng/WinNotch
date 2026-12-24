use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::WinPlatformError;

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, RPC_E_CHANGED_MODE, S_OK,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::IDataObject;
#[cfg(target_os = "windows")]
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, DoDragDrop, IDropSource,
    IDropSource_Impl, OleInitialize, OleUninitialize,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::{
    BHID_DataObject, ILCreateFromPathW, ILFree, IShellItem, IShellItemArray,
    SHCreateItemFromParsingName, SHCreateShellItemArrayFromIDLists,
    SHCreateShellItemArrayFromShellItem,
};
#[cfg(target_os = "windows")]
use windows::core::{BOOL, HRESULT, PCWSTR, implement};

static INTERNAL_DRAG_OUT_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Result reported when a native Win32 `DoDragDrop` file drag session finishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragOutOutcome {
    DroppedCopy,
    DroppedLink,
    DroppedOther,
    Cancelled,
}

/// Returns `true` while an internal file drag-out session initiated by WinNotch is in progress.
///
/// Used to suppress `DragWake` and `notch_win`'s `IDropTarget` so dragged-out files are never
/// immediately re-ingested by the notch.
pub fn is_internal_drag_out_active() -> bool {
    INTERNAL_DRAG_OUT_ACTIVE.load(Ordering::SeqCst)
}

struct InternalDragOutGuard;

impl InternalDragOutGuard {
    fn enter() -> Self {
        INTERNAL_DRAG_OUT_ACTIVE.store(true, Ordering::SeqCst);
        Self
    }
}

impl Drop for InternalDragOutGuard {
    fn drop(&mut self) {
        INTERNAL_DRAG_OUT_ACTIVE.store(false, Ordering::SeqCst);
    }
}

/// Starts a synchronous Win32 Shell `DoDragDrop` file drag session on the calling STA thread.
///
/// Callers MUST invoke this outside any GPUI `Entity` / `Window` / `App` borrow because
/// `DoDragDrop` runs a modal OLE message loop until the user drops or cancels.
pub fn start_file_drag(paths: &[PathBuf]) -> Result<DragOutOutcome, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let valid_paths: Vec<PathBuf> = paths.iter().filter(|p| p.exists()).cloned().collect();
        if valid_paths.is_empty() {
            return Err(WinPlatformError::PlatformCallFailed(
                "no existing files available for drag-out".to_owned(),
            ));
        }

        let _internal_guard = InternalDragOutGuard::enter();
        let _ole = OleDragGuard::init()?;
        let data_object = create_shell_data_object(&valid_paths)?;
        let drop_source: IDropSource = ShellDropSource.into();

        let mut effect = DROPEFFECT_NONE;
        let hr = unsafe {
            DoDragDrop(
                &data_object,
                &drop_source,
                DROPEFFECT_COPY | DROPEFFECT_LINK,
                &mut effect,
            )
        };

        let outcome = if hr == DRAGDROP_S_DROP {
            if (effect.0 & DROPEFFECT_COPY.0) != 0 {
                DragOutOutcome::DroppedCopy
            } else if (effect.0 & DROPEFFECT_LINK.0) != 0 {
                DragOutOutcome::DroppedLink
            } else {
                DragOutOutcome::DroppedOther
            }
        } else if hr == DRAGDROP_S_CANCEL {
            DragOutOutcome::Cancelled
        } else {
            return Err(WinPlatformError::PlatformCallFailed(format!(
                "DoDragDrop failed: {hr:?}"
            )));
        };

        tracing::info!(
            count = valid_paths.len(),
            ?outcome,
            "[drag-out] DoDragDrop finished"
        );
        Ok(outcome)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = paths;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Converts a path to a clean null-terminated UTF-16 buffer (stripping Windows verbatim prefixes).
pub(crate) fn clean_windows_path_wide(path: &Path) -> Vec<u16> {
    let clean = clean_windows_path_str(path);
    let mut wide: Vec<u16> = clean.encode_utf16().collect();
    wide.push(0);
    wide
}

/// Strips Windows `\\?\` and `\\?\UNC\` prefixes so Shell APIs accept the path reliably.
pub(crate) fn clean_windows_path_str(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        raw.into_owned()
    }
}

#[cfg(target_os = "windows")]
struct OleDragGuard {
    initialized: bool,
}

#[cfg(target_os = "windows")]
impl OleDragGuard {
    fn init() -> Result<Self, WinPlatformError> {
        match unsafe { OleInitialize(None) } {
            Ok(()) => Ok(Self { initialized: true }),
            Err(err) if err.code() == RPC_E_CHANGED_MODE => {
                tracing::error!(
                    hresult = ?err.code(),
                    "[drag-out] OleInitialize returned RPC_E_CHANGED_MODE; DoDragDrop requires STA"
                );
                Err(WinPlatformError::PlatformCallFailed(format!(
                    "OleInitialize failed with RPC_E_CHANGED_MODE: {err}"
                )))
            }
            Err(err) => Err(WinPlatformError::PlatformCallFailed(format!(
                "OleInitialize failed: {err}"
            ))),
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for OleDragGuard {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { OleUninitialize() };
        }
    }
}

#[cfg(target_os = "windows")]
struct PidlList(Vec<*mut ITEMIDLIST>);

#[cfg(target_os = "windows")]
impl Drop for PidlList {
    fn drop(&mut self) {
        for pidl in self.0.drain(..) {
            if !pidl.is_null() {
                unsafe { ILFree(Some(pidl.cast_const())) };
            }
        }
    }
}

#[cfg(target_os = "windows")]
#[implement(IDropSource)]
struct ShellDropSource;

#[cfg(target_os = "windows")]
#[allow(non_snake_case)]
impl IDropSource_Impl for ShellDropSource_Impl {
    fn QueryContinueDrag(&self, fescapepressed: BOOL, grfkeystate: MODIFIERKEYS_FLAGS) -> HRESULT {
        if fescapepressed.as_bool() {
            DRAGDROP_S_CANCEL
        } else if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

#[cfg(target_os = "windows")]
fn create_shell_data_object(paths: &[PathBuf]) -> Result<IDataObject, WinPlatformError> {
    let mut pidls = PidlList(Vec::with_capacity(paths.len()));
    for path in paths {
        let wide = clean_windows_path_wide(path);
        let pidl = unsafe { ILCreateFromPathW(PCWSTR(wide.as_ptr())) };
        if !pidl.is_null() {
            pidls.0.push(pidl);
        }
    }

    if !pidls.0.is_empty() {
        let const_pidls: Vec<*const ITEMIDLIST> = pidls.0.iter().map(|p| p.cast_const()).collect();
        let array: IShellItemArray = unsafe { SHCreateShellItemArrayFromIDLists(&const_pidls) }
            .map_err(|err| {
                WinPlatformError::PlatformCallFailed(format!(
                    "SHCreateShellItemArrayFromIDLists failed: {err}"
                ))
            })?;
        return unsafe { array.BindToHandler::<_, IDataObject>(None, &BHID_DataObject) }.map_err(
            |err| {
                WinPlatformError::PlatformCallFailed(format!(
                    "IShellItemArray::BindToHandler(BHID_DataObject) failed: {err}"
                ))
            },
        );
    }

    let first = paths.first().ok_or_else(|| {
        WinPlatformError::PlatformCallFailed("no valid paths for Shell data object".to_owned())
    })?;
    let wide = clean_windows_path_wide(first);
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }
        .map_err(|err| {
            WinPlatformError::PlatformCallFailed(format!(
                "SHCreateItemFromParsingName failed: {err}"
            ))
        })?;
    let array: IShellItemArray =
        unsafe { SHCreateShellItemArrayFromShellItem(&item) }.map_err(|err| {
            WinPlatformError::PlatformCallFailed(format!(
                "SHCreateShellItemArrayFromShellItem failed: {err}"
            ))
        })?;
    unsafe { array.BindToHandler::<_, IDataObject>(None, &BHID_DataObject) }.map_err(|err| {
        WinPlatformError::PlatformCallFailed(format!(
            "IShellItemArray::BindToHandler fallback failed: {err}"
        ))
    })
}

#[cfg(test)]
#[path = "../../../tests/win_platform/drag_out_tests.rs"]
mod tests;
