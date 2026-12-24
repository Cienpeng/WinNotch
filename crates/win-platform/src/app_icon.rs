use std::path::Path;

use crate::WinPlatformError;
use crate::drag_out::clean_windows_path_str;

#[cfg(target_os = "windows")]
use image::{DynamicImage, ImageFormat, RgbaImage};
#[cfg(target_os = "windows")]
use std::io::Cursor;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, SIZE};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ,
};
#[cfg(target_os = "windows")]
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SHGetFileInfoW, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
#[cfg(target_os = "windows")]
use windows::core::PCWSTR;

/// Extracts a high-DPI transparent PNG icon for `.lnk`, `.exe`, or Shell item paths in memory.
pub fn extract_app_icon_png(path: &Path, size_px: u32) -> Result<Vec<u8>, WinPlatformError> {
    #[cfg(target_os = "windows")]
    {
        let clamped_size = size_px.clamp(16, 128) as i32;
        let clean = clean_windows_path_str(path);
        if clean.is_empty() {
            return Err(WinPlatformError::PlatformCallFailed(
                "empty app path".to_owned(),
            ));
        }
        let mut wide: Vec<u16> = clean.encode_utf16().collect();
        wide.push(0);

        let _com = ComGuard::init_sta();
        match extract_via_shell_image_factory(&wide, clamped_size) {
            Ok(png) => Ok(png),
            Err(primary_err) => {
                tracing::debug!(
                    ?primary_err,
                    path = clean,
                    "[app-icon] IShellItemImageFactory failed; trying SHGetFileInfoW fallback"
                );
                extract_via_shgetfileinfo(&wide)
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (path, size_px);
        Err(WinPlatformError::UnsupportedPlatform)
    }
}

/// Converts top-down BGRA pixels into straight RGBA pixels (optionally applying a 1bpp-expanded mask).
#[allow(dead_code)]
pub(crate) fn bgra_to_rgba(bgra: &[u8], mask_bgra: Option<&[u8]>, unpremultiply: bool) -> Vec<u8> {
    let pixel_count = bgra.len() / 4;
    let mut rgba = vec![0_u8; pixel_count * 4];
    let mut any_alpha = false;
    for i in 0..pixel_count {
        let base = i * 4;
        let a = bgra[base + 3];
        if a != 0 {
            any_alpha = true;
        }
        let (r, g, b) = if unpremultiply && a > 0 && a < 255 {
            let a_u32 = u32::from(a);
            (
                ((u32::from(bgra[base + 2]) * 255 + a_u32 / 2) / a_u32).min(255) as u8,
                ((u32::from(bgra[base + 1]) * 255 + a_u32 / 2) / a_u32).min(255) as u8,
                ((u32::from(bgra[base]) * 255 + a_u32 / 2) / a_u32).min(255) as u8,
            )
        } else {
            (bgra[base + 2], bgra[base + 1], bgra[base])
        };
        rgba[base] = r;
        rgba[base + 1] = g;
        rgba[base + 2] = b;
        rgba[base + 3] = a;
    }

    if !any_alpha {
        if let Some(mask) = mask_bgra
            && mask.len() >= pixel_count * 4
        {
            for i in 0..pixel_count {
                let base = i * 4;
                // In Win32 ICONINFO hbmMask, black (0) = opaque, white (!=0) = transparent.
                let is_transparent = mask[base] != 0 || mask[base + 1] != 0 || mask[base + 2] != 0;
                rgba[base + 3] = if is_transparent { 0 } else { 255 };
            }
        } else {
            for i in 0..pixel_count {
                rgba[i * 4 + 3] = 255;
            }
        }
    }
    rgba
}

#[cfg(target_os = "windows")]
struct ComGuard {
    should_uninit: bool,
}

#[cfg(target_os = "windows")]
impl ComGuard {
    fn init_sta() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Self {
                should_uninit: true,
            }
        } else {
            let _ = hr == RPC_E_CHANGED_MODE;
            Self {
                should_uninit: false,
            }
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(target_os = "windows")]
struct OwnedBitmap(HBITMAP);

#[cfg(target_os = "windows")]
impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { DeleteObject(HGDIOBJ(self.0.0)) };
        }
    }
}

#[cfg(target_os = "windows")]
struct OwnedDc(HDC);

#[cfg(target_os = "windows")]
impl Drop for OwnedDc {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { DeleteDC(self.0) };
        }
    }
}

#[cfg(target_os = "windows")]
struct OwnedIcon(HICON);

#[cfg(target_os = "windows")]
impl Drop for OwnedIcon {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { DestroyIcon(self.0) };
        }
    }
}

#[cfg(target_os = "windows")]
fn extract_via_shell_image_factory(
    wide: &[u16],
    size_px: i32,
) -> Result<Vec<u8>, WinPlatformError> {
    let factory: IShellItemImageFactory =
        unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }.map_err(|err| {
            WinPlatformError::PlatformCallFailed(format!("SHCreateItemFromParsingName: {err}"))
        })?;
    let hbm = unsafe {
        factory.GetImage(
            SIZE {
                cx: size_px,
                cy: size_px,
            },
            SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
        )
    }
    .map_err(|err| WinPlatformError::PlatformCallFailed(format!("GetImage: {err}")))?;
    let bitmap = OwnedBitmap(hbm);
    let (bgra, w, h) = read_bitmap_bgra(bitmap.0)?;
    let rgba = bgra_to_rgba(&bgra, None, true);
    encode_rgba_png(w, h, rgba)
}

#[cfg(target_os = "windows")]
fn extract_via_shgetfileinfo(wide: &[u16]) -> Result<Vec<u8>, WinPlatformError> {
    let mut sfi = SHFILEINFOW::default();
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut sfi),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if ok == 0 || sfi.hIcon.is_invalid() {
        return Err(WinPlatformError::PlatformCallFailed(
            "SHGetFileInfoW returned no icon".to_owned(),
        ));
    }
    let icon = OwnedIcon(sfi.hIcon);

    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(icon.0, &mut info) }
        .map_err(|err| WinPlatformError::PlatformCallFailed(format!("GetIconInfo: {err}")))?;
    let color_bmp = OwnedBitmap(info.hbmColor);
    let mask_bmp = OwnedBitmap(info.hbmMask);

    if color_bmp.0.is_invalid() {
        return Err(WinPlatformError::PlatformCallFailed(
            "GetIconInfo returned invalid color bitmap".to_owned(),
        ));
    }
    let (bgra, w, h) = read_bitmap_bgra(color_bmp.0)?;
    let mask_bgra = if !mask_bmp.0.is_invalid() {
        read_bitmap_bgra(mask_bmp.0)
            .ok()
            .filter(|(_, mw, mh)| *mw == w && *mh == h)
            .map(|(bytes, _, _)| bytes)
    } else {
        None
    };
    let rgba = bgra_to_rgba(&bgra, mask_bgra.as_deref(), false);
    encode_rgba_png(w, h, rgba)
}

#[cfg(target_os = "windows")]
fn read_bitmap_bgra(hbm: HBITMAP) -> Result<(Vec<u8>, u32, u32), WinPlatformError> {
    let mut bmp = BITMAP::default();
    let copied = unsafe {
        GetObjectW(
            HGDIOBJ(hbm.0),
            size_of::<BITMAP>() as i32,
            Some((&raw mut bmp).cast()),
        )
    };
    if copied == 0 || bmp.bmWidth <= 0 || bmp.bmHeight == 0 {
        return Err(WinPlatformError::PlatformCallFailed(
            "GetObjectW returned invalid bitmap metrics".to_owned(),
        ));
    }
    let width = bmp.bmWidth as u32;
    let height = bmp.bmHeight.unsigned_abs();
    let dc = OwnedDc(unsafe { CreateCompatibleDC(None) });
    if dc.0.is_invalid() {
        return Err(WinPlatformError::PlatformCallFailed(
            "CreateCompatibleDC failed".to_owned(),
        ));
    }

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32), // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut buf = vec![0_u8; (width as usize) * (height as usize) * 4];
    let lines = unsafe {
        GetDIBits(
            dc.0,
            hbm,
            0,
            height,
            Some(buf.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines == 0 {
        return Err(WinPlatformError::PlatformCallFailed(
            "GetDIBits failed".to_owned(),
        ));
    }
    Ok((buf, width, height))
}

#[cfg(target_os = "windows")]
fn encode_rgba_png(width: u32, height: u32, rgba: Vec<u8>) -> Result<Vec<u8>, WinPlatformError> {
    let image = RgbaImage::from_raw(width, height, rgba).ok_or_else(|| {
        WinPlatformError::PlatformCallFailed("failed to construct RGBA icon image".to_owned())
    })?;
    let mut png = Vec::new();
    DynamicImage::ImageRgba8(image)
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .map_err(|err| WinPlatformError::PlatformCallFailed(format!("encode icon PNG: {err}")))?;
    Ok(png)
}

#[cfg(test)]
#[path = "../../../tests/win_platform/app_icon_tests.rs"]
mod tests;
