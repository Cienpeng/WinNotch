use std::marker::PhantomData;
use std::path::PathBuf;

pub use core_state::DropTargetEvent;
use tokio::sync::mpsc;

use crate::{PlatformWindowHandle, WinPlatformError};

#[cfg(target_os = "windows")]
use std::cell::Cell;
#[cfg(target_os = "windows")]
use std::ffi::OsString;
#[cfg(target_os = "windows")]
use std::os::windows::ffi::OsStringExt;
#[cfg(target_os = "windows")]
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use crate::hwnd::to_hwnd;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{
    DRAGDROP_E_NOTREGISTERED, HWND, POINTL, RPC_E_CHANGED_MODE, S_OK,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
    OleInitialize, OleUninitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
#[cfg(target_os = "windows")]
use windows::Win32::System::Threading::GetCurrentThreadId;
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::{DragAcceptFiles, DragQueryFileW, HDROP};
#[cfg(target_os = "windows")]
use windows::core::{Ref, implement};

/// Receiver half for Win32 OLE drag-and-drop events emitted by `notch_win`.
pub type DropTargetReceiver = mpsc::UnboundedReceiver<DropTargetEvent>;

/// RAII guard revoking the registered OLE `IDropTarget` and uninitializing OLE on its owner thread.
pub struct DropTargetGuard {
    #[cfg(target_os = "windows")]
    hwnd: HWND,
    #[cfg(target_os = "windows")]
    ole_initialized: bool,
    #[cfg(target_os = "windows")]
    owner_thread_id: u32,
    _not_send_sync: PhantomData<*const ()>,
}

impl Drop for DropTargetGuard {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        {
            let current_thread_id = unsafe { GetCurrentThreadId() };
            if current_thread_id != self.owner_thread_id {
                tracing::warn!(
                    owner_thread_id = self.owner_thread_id,
                    current_thread_id,
                    "[drop-target] dropped outside STA owner thread; skipping RevokeDragDrop/OleUninitialize"
                );
                return;
            }
            match unsafe { RevokeDragDrop(self.hwnd) } {
                Ok(()) => {}
                Err(err) if err.code() == DRAGDROP_E_NOTREGISTERED => {}
                Err(err) => {
                    tracing::warn!(hresult = ?err.code(), ?err, "[drop-target] RevokeDragDrop failed during drop");
                }
            }
            if self.ole_initialized {
                unsafe { OleUninitialize() };
                self.ole_initialized = false;
            }
        }
    }
}

/// Initializes OLE on the current UI STA thread and registers an `IDropTarget` for `CF_HDROP`.
///
/// Safely disables legacy `WM_DROPFILES` (`DragAcceptFiles(false)`) and revokes any pre-existing
/// drop target (such as GPUI's default window handler) to avoid registration conflicts.
pub fn register_drop_target(
    handle: PlatformWindowHandle,
) -> Result<(DropTargetGuard, DropTargetReceiver), WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = to_hwnd(handle)?;
        let owner_thread_id = unsafe { GetCurrentThreadId() };

        match unsafe { OleInitialize(None) } {
            Ok(()) => {
                tracing::info!(
                    thread_id = owner_thread_id,
                    "[drop-target] OleInitialize succeeded on UI STA thread (S_OK/S_FALSE; paired OleUninitialize registered)"
                );
            }
            Err(err) if err.code() == RPC_E_CHANGED_MODE => {
                tracing::error!(
                    thread_id = owner_thread_id,
                    hresult = ?err.code(),
                    "[drop-target] OleInitialize returned RPC_E_CHANGED_MODE (thread already MTA); RegisterDragDrop requires STA"
                );
                return Err(WinPlatformError::PlatformCallFailed(format!(
                    "OleInitialize failed with RPC_E_CHANGED_MODE: {err}"
                )));
            }
            Err(err) => {
                tracing::error!(
                    thread_id = owner_thread_id,
                    hresult = ?err.code(),
                    ?err,
                    "[drop-target] OleInitialize failed"
                );
                return Err(WinPlatformError::PlatformCallFailed(err.to_string()));
            }
        }

        // Prevent legacy WM_DROPFILES from conflicting with OLE IDropTarget.
        unsafe { DragAcceptFiles(hwnd, false) };

        match unsafe { RevokeDragDrop(hwnd) } {
            Ok(()) => {
                tracing::debug!(
                    "[drop-target] revoked pre-existing OLE IDropTarget before registering blackhole target"
                );
            }
            Err(err) if err.code() == DRAGDROP_E_NOTREGISTERED => {}
            Err(err) => {
                tracing::warn!(
                    hresult = ?err.code(),
                    ?err,
                    "[drop-target] RevokeDragDrop returned unexpected status before registration"
                );
            }
        }

        let (tx, rx) = mpsc::unbounded_channel();
        let handler = NotchDropTarget {
            tx,
            has_valid_files: Cell::new(false),
            last_drag_over: Cell::new(None),
        };
        let target: IDropTarget = handler.into();

        if let Err(err) = unsafe { RegisterDragDrop(hwnd, &target) } {
            tracing::error!(
                thread_id = owner_thread_id,
                hresult = ?err.code(),
                ?err,
                "[drop-target] RegisterDragDrop failed on notch_win; balancing OleUninitialize"
            );
            unsafe { OleUninitialize() };
            return Err(WinPlatformError::PlatformCallFailed(format!(
                "RegisterDragDrop failed: {err}"
            )));
        }

        tracing::info!(
            thread_id = owner_thread_id,
            "[drop-target] registered Win32 OLE IDropTarget on notch_win"
        );
        Ok((
            DropTargetGuard {
                hwnd,
                ole_initialized: true,
                owner_thread_id,
                _not_send_sync: PhantomData,
            },
            rx,
        ))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = handle;
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
struct StgMediumGuard(STGMEDIUM);

#[cfg(target_os = "windows")]
impl Drop for StgMediumGuard {
    fn drop(&mut self) {
        unsafe { ReleaseStgMedium(&mut self.0) };
    }
}

#[cfg(target_os = "windows")]
#[implement(IDropTarget)]
struct NotchDropTarget {
    tx: mpsc::UnboundedSender<DropTargetEvent>,
    has_valid_files: Cell<bool>,
    last_drag_over: Cell<Option<Instant>>,
}

#[cfg(target_os = "windows")]
impl NotchDropTarget {
    fn hdrop_format() -> FORMATETC {
        FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: core::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        }
    }

    fn set_drop_effect(pdweffect: *mut DROPEFFECT, effect: DROPEFFECT) {
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = effect;
            }
        }
    }

    fn extract_paths(data_obj: &IDataObject) -> Vec<PathBuf> {
        let format = Self::hdrop_format();
        let Ok(medium) = (unsafe { data_obj.GetData(&format) }) else {
            return Vec::new();
        };
        let guard = StgMediumGuard(medium);
        if guard.0.tymed != TYMED_HGLOBAL.0 as u32 {
            return Vec::new();
        }
        let hglobal = unsafe { guard.0.u.hGlobal };
        if hglobal.is_invalid() {
            return Vec::new();
        }
        let hdrop = HDROP(hglobal.0);
        let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
        let mut paths = Vec::with_capacity(count as usize);
        for index in 0..count {
            let needed = unsafe { DragQueryFileW(hdrop, index, None) };
            if needed == 0 {
                continue;
            }
            let mut buf = vec![0u16; needed as usize + 1];
            let copied = unsafe { DragQueryFileW(hdrop, index, Some(&mut buf)) };
            if let Some(path) = decode_wide_path(&buf, copied as usize) {
                paths.push(path);
            }
        }
        paths
    }
}

#[cfg(target_os = "windows")]
#[allow(non_snake_case)]
impl IDropTarget_Impl for NotchDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Ref<IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        if crate::drag_out::is_internal_drag_out_active() {
            self.has_valid_files.set(false);
            NotchDropTarget::set_drop_effect(pdweffect, DROPEFFECT_NONE);
            return Ok(());
        }
        let valid = pdataobj.as_ref().is_some_and(|obj| {
            let format = NotchDropTarget::hdrop_format();
            unsafe { obj.QueryGetData(&format) == S_OK }
        });
        self.has_valid_files.set(valid);
        if valid {
            NotchDropTarget::set_drop_effect(pdweffect, DROPEFFECT_COPY);
            let _ = self.tx.send(DropTargetEvent::DragEnter);
        } else {
            NotchDropTarget::set_drop_effect(pdweffect, DROPEFFECT_NONE);
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        if crate::drag_out::is_internal_drag_out_active() {
            self.has_valid_files.set(false);
            NotchDropTarget::set_drop_effect(pdweffect, DROPEFFECT_NONE);
            return Ok(());
        }
        if self.has_valid_files.get() {
            NotchDropTarget::set_drop_effect(pdweffect, DROPEFFECT_COPY);
            let now = Instant::now();
            let should_send = self.last_drag_over.get().is_none_or(|prev| {
                now.saturating_duration_since(prev) >= Duration::from_millis(50)
            });
            if should_send {
                self.last_drag_over.set(Some(now));
                let _ = self.tx.send(DropTargetEvent::DragOver);
            }
        } else {
            NotchDropTarget::set_drop_effect(pdweffect, DROPEFFECT_NONE);
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        let was_valid = self.has_valid_files.replace(false);
        self.last_drag_over.set(None);
        if was_valid {
            let _ = self.tx.send(DropTargetEvent::DragLeave);
        }
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Ref<IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        if crate::drag_out::is_internal_drag_out_active() {
            self.has_valid_files.set(false);
            NotchDropTarget::set_drop_effect(pdweffect, DROPEFFECT_NONE);
            return Ok(());
        }
        self.has_valid_files.set(false);
        let Some(data_obj) = pdataobj.as_ref() else {
            NotchDropTarget::set_drop_effect(pdweffect, DROPEFFECT_NONE);
            return Ok(());
        };
        let paths = NotchDropTarget::extract_paths(data_obj);
        if paths.is_empty() {
            NotchDropTarget::set_drop_effect(pdweffect, DROPEFFECT_NONE);
            let _ = self.tx.send(DropTargetEvent::DragLeave);
        } else {
            // Always report DROPEFFECT_COPY — never DROPEFFECT_MOVE (zero-copy safety).
            NotchDropTarget::set_drop_effect(pdweffect, DROPEFFECT_COPY);
            let _ = self.tx.send(DropTargetEvent::Dropped(paths));
        }
        Ok(())
    }
}

#[cfg(any(target_os = "windows", test))]
fn decode_wide_path(buf: &[u16], copied_len: usize) -> Option<PathBuf> {
    if copied_len == 0 || copied_len > buf.len() {
        return None;
    }
    let slice = &buf[..copied_len];
    let trimmed = match slice.iter().position(|&ch| ch == 0) {
        Some(pos) => &slice[..pos],
        None => slice,
    };
    if trimmed.is_empty() {
        return None;
    }
    #[cfg(target_os = "windows")]
    {
        Some(PathBuf::from(OsString::from_wide(trimmed)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        String::from_utf16(trimmed).ok().map(PathBuf::from)
    }
}

#[cfg(test)]
#[path = "../../../tests/win_platform/drop_target_tests.rs"]
mod tests;
