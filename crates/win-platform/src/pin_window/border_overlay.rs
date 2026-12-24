use std::sync::Once;

use pin_window::BorderStyle;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HDC,
    HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GW_HWNDPREV, GetWindow, HWND_TOPMOST,
    RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

use crate::{PhysicalRect, WinPlatformError};

use super::border_pixels::{
    BorderStripLayout, compute_border_strips, compute_overlay_rect, render_strip_into,
};
use super::win_ops::WindowVisualState;

static REGISTER_CLASS_ONCE: Once = Once::new();
const OVERLAY_CLASS_NAME: windows::core::PCWSTR = w!("WinNotchPinBorderOverlay");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OverlayRenderKey {
    width: u32,
    height: u32,
    maximized: bool,
    dpi_milli: u32,
}

/// Four-strip click-through, non-activating `UpdateLayeredWindow` border overlay.
/// Keeps rounded anti-aliased corners while slashing 4K DWM VRAM from ~33 MB to <0.5 MB.
pub(crate) struct BorderOverlay {
    hwnds: [HWND; 4],
    layouts: [Option<BorderStripLayout>; 4],
    visible: bool,
    cached_key: Option<OverlayRenderKey>,
    mem_dc: MemDcGuard,
}

impl BorderOverlay {
    /// Creates four hidden click-through topmost strip overlay windows sharing a single memory DC.
    pub(crate) fn create() -> Result<Self, WinPlatformError> {
        ensure_overlay_class();
        let hinstance = unsafe { GetModuleHandleW(None) }
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
        let ex_style =
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;

        let mut hwnds = [HWND::default(); 4];
        for idx in 0..hwnds.len() {
            let hwnd = match unsafe {
                CreateWindowExW(
                    ex_style,
                    OVERLAY_CLASS_NAME,
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    None,
                    None,
                    Some(hinstance.into()),
                    None,
                )
            } {
                Ok(hwnd) => hwnd,
                Err(err) => {
                    for prev in &hwnds[..idx] {
                        if !prev.0.is_null() {
                            let _ = unsafe { DestroyWindow(*prev) };
                        }
                    }
                    return Err(WinPlatformError::PlatformCallFailed(err.to_string()));
                }
            };
            hwnds[idx] = hwnd;
        }

        let screen_dc = ScreenDcGuard(unsafe { GetDC(None) });
        let mem_dc = if screen_dc.0.0.is_null() {
            MemDcGuard(HDC::default())
        } else {
            MemDcGuard(unsafe { CreateCompatibleDC(Some(screen_dc.0)) })
        };

        Ok(Self {
            hwnds,
            layouts: [None; 4],
            visible: false,
            cached_key: None,
            mem_dc,
        })
    }

    /// Synchronizes size, strip DIB pixels (only on size/DPI/maximized change), position, and Z-order.
    pub(crate) fn sync(
        &mut self,
        target_hwnd: HWND,
        state: &WindowVisualState,
        style: BorderStyle,
    ) {
        if !state.visible
            || state.minimized
            || state.cloaked
            || state.rect.width <= 0
            || state.rect.height <= 0
        {
            self.hide();
            return;
        }

        let overlay_rect = compute_overlay_rect(
            state.rect,
            state.maximized,
            style.clamped_thickness(),
            state.dpi_scale,
        );
        let width = overlay_rect.width.max(1) as u32;
        let height = overlay_rect.height.max(1) as u32;
        let render_key = OverlayRenderKey {
            width,
            height,
            maximized: state.maximized,
            dpi_milli: (state.dpi_scale * 1000.0).round() as u32,
        };

        let size_changed = self.cached_key != Some(render_key);
        if size_changed {
            let layouts =
                compute_border_strips(width, height, style, state.dpi_scale, state.maximized);
            let screen_dc = ScreenDcGuard(unsafe { GetDC(None) });
            if screen_dc.0.0.is_null() {
                return;
            }
            if self.mem_dc.0.0.is_null() {
                self.mem_dc = MemDcGuard(unsafe { CreateCompatibleDC(Some(screen_dc.0)) });
                if self.mem_dc.0.0.is_null() {
                    return;
                }
            }

            let mut ok = true;
            for (idx, strip_opt) in layouts.iter().enumerate() {
                let hwnd = self.hwnds[idx];
                let Some(strip) = *strip_opt else {
                    let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
                    continue;
                };
                let strip_rect = PhysicalRect::new(
                    overlay_rect.x + strip.offset_x,
                    overlay_rect.y + strip.offset_y,
                    strip.width as i32,
                    strip.height as i32,
                );
                if apply_strip_layered(
                    hwnd,
                    screen_dc.0,
                    self.mem_dc.0,
                    strip_rect,
                    width,
                    height,
                    strip,
                    style,
                    state.dpi_scale,
                    state.maximized,
                )
                .is_err()
                {
                    tracing::warn!(
                        width = strip.width,
                        height = strip.height,
                        strip = idx,
                        "[pin-window] UpdateLayeredWindow failed for border strip"
                    );
                    ok = false;
                }
            }
            if !ok {
                return;
            }
            self.layouts = layouts;
            self.cached_key = Some(render_key);
        }

        // Update position and Z-order for active strips without redundant geometry flags after ULW.
        let mut insert_after = unsafe { GetWindow(target_hwnd, GW_HWNDPREV) }.ok();
        let any_already_above = insert_after.is_some_and(|h| self.hwnds.contains(&h));
        for (idx, strip_opt) in self.layouts.iter().enumerate() {
            let Some(strip) = *strip_opt else {
                continue;
            };
            let hwnd = self.hwnds[idx];
            let x = overlay_rect.x + strip.offset_x;
            let y = overlay_rect.y + strip.offset_y;
            let mut flags = SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOSIZE;
            if size_changed {
                flags |= SWP_NOMOVE;
            }
            let z_hwnd = if any_already_above && self.visible {
                flags |= SWP_NOZORDER;
                None
            } else {
                match insert_after {
                    Some(prev) if !prev.0.is_null() && prev != hwnd => Some(prev),
                    _ => Some(HWND_TOPMOST),
                }
            };
            let _ = unsafe { SetWindowPos(hwnd, z_hwnd, x, y, 0, 0, flags) };
            insert_after = Some(hwnd);
        }
        self.visible = true;
    }

    /// Hides all border strip windows without destroying their HWNDs or cached render key.
    pub(crate) fn hide(&mut self) {
        if self.visible {
            for hwnd in &self.hwnds {
                if !hwnd.0.is_null() {
                    let _ = unsafe { ShowWindow(*hwnd, SW_HIDE) };
                }
            }
            self.visible = false;
        }
    }
}

impl Drop for BorderOverlay {
    fn drop(&mut self) {
        for hwnd in &mut self.hwnds {
            if !hwnd.0.is_null() {
                let _ = unsafe { DestroyWindow(*hwnd) };
                *hwnd = HWND::default();
            }
        }
    }
}

fn ensure_overlay_class() {
    REGISTER_CLASS_ONCE.call_once(|| {
        let hinstance = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: OVERLAY_CLASS_NAME,
            ..Default::default()
        };
        let _ = unsafe { RegisterClassW(&wc) };
    });
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[allow(clippy::too_many_arguments)]
fn apply_strip_layered(
    hwnd: HWND,
    screen_dc: HDC,
    mem_dc: HDC,
    strip_rect: PhysicalRect,
    full_width: u32,
    full_height: u32,
    strip: BorderStripLayout,
    style: BorderStyle,
    dpi_scale: f32,
    maximized: bool,
) -> Result<(), WinPlatformError> {
    let width = strip_rect.width.max(1);
    let height = strip_rect.height.max(1);
    let byte_len = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits_ptr: *mut core::ffi::c_void = core::ptr::null_mut();
    let hbitmap =
        unsafe { CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) }
            .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))?;
    let bitmap_guard = BitmapGuard(hbitmap);
    if bits_ptr.is_null() {
        return Err(WinPlatformError::PlatformCallFailed(
            "CreateDIBSection returned null buffer".to_owned(),
        ));
    }

    // Write rasterized premultiplied BGRA pixels directly into DIB section memory (zero temp Vec/memcpy).
    let dst = unsafe { core::slice::from_raw_parts_mut(bits_ptr.cast::<u8>(), byte_len) };
    render_strip_into(
        dst,
        full_width,
        full_height,
        strip,
        style,
        dpi_scale,
        maximized,
    );

    let _select_guard = SelectGuard {
        dc: mem_dc,
        prev: unsafe { SelectObject(mem_dc, bitmap_guard.0.into()) },
    };

    let dst_pt = POINT {
        x: strip_rect.x,
        y: strip_rect.y,
    };
    let size = SIZE {
        cx: width,
        cy: height,
    };
    let src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };

    unsafe {
        UpdateLayeredWindow(
            hwnd,
            Some(screen_dc),
            Some(&dst_pt),
            Some(&size),
            Some(mem_dc),
            Some(&src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
    }
    .map_err(|err| WinPlatformError::PlatformCallFailed(err.to_string()))
}

struct ScreenDcGuard(HDC);
impl Drop for ScreenDcGuard {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            let _ = unsafe { ReleaseDC(None, self.0) };
        }
    }
}

struct MemDcGuard(HDC);
impl Drop for MemDcGuard {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            let _ = unsafe { DeleteDC(self.0) };
        }
    }
}

struct BitmapGuard(windows::Win32::Graphics::Gdi::HBITMAP);
impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            let _ = unsafe { DeleteObject(self.0.into()) };
        }
    }
}

struct SelectGuard {
    dc: HDC,
    prev: HGDIOBJ,
}
impl Drop for SelectGuard {
    fn drop(&mut self) {
        if !self.prev.0.is_null() {
            let _ = unsafe { SelectObject(self.dc, self.prev) };
        }
    }
}
