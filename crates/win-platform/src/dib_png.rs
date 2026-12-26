use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::{ColorType, ImageEncoder as _, ImageFormat, RgbaImage};

use crate::WinPlatformError;

const MAX_IMAGE_DIM: u32 = 16_384;
const MAX_RAW_PIXEL_BYTES: usize = 128 * 1024 * 1024;
const BITMAPINFOHEADER_SIZE: usize = 40;
const BITMAPFILEHEADER_SIZE: usize = 14;
const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;

/// Reads `(width, height)` from a PNG header if `bytes` is a valid IHDR-containing PNG.
pub(crate) fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < 24 || !bytes.starts_with(&MAGIC) || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (width > 0 && height > 0 && width <= MAX_IMAGE_DIM && height <= MAX_IMAGE_DIM)
        .then_some((width, height))
}

/// Converts raw Win32 `CF_DIB` / `CF_DIBV5` bytes into PNG bytes + `(width, height)`.
///
/// Normalizes 32-bit GDI screenshots whose alpha channel is all zero to opaque (`255`).
pub fn convert_dib_to_png(dib: &[u8]) -> Result<(Vec<u8>, u32, u32), WinPlatformError> {
    dib_to_png(dib)
}

/// Converts raw Win32 `CF_DIB` / `CF_DIBV5` bytes into PNG bytes + `(width, height)`.
///
/// Normalizes 32-bit GDI screenshots whose alpha channel is all zero to opaque (`255`).
pub(crate) fn dib_to_png(dib: &[u8]) -> Result<(Vec<u8>, u32, u32), WinPlatformError> {
    if dib.len() < BITMAPINFOHEADER_SIZE {
        return Err(WinPlatformError::PlatformCallFailed(
            "clipboard DIB header too short".to_owned(),
        ));
    }

    let bi_size = read_u32_le(dib, 0)? as usize;
    let raw_width = read_i32_le(dib, 4)?;
    let raw_height = read_i32_le(dib, 8)?;
    let bit_count = read_u16_le(dib, 14)?;
    let compression = read_u32_le(dib, 16)?;
    let clr_used = read_u32_le(dib, 32)? as usize;

    if bi_size < BITMAPINFOHEADER_SIZE || bi_size > dib.len() {
        return Err(WinPlatformError::PlatformCallFailed(
            "invalid DIB header size".to_owned(),
        ));
    }
    if raw_width <= 0 || raw_height == 0 || raw_height == i32::MIN {
        return Err(WinPlatformError::PlatformCallFailed(
            "invalid DIB dimensions".to_owned(),
        ));
    }

    let width = raw_width as u32;
    let height = raw_height.unsigned_abs();
    if width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return Err(WinPlatformError::PlatformCallFailed(
            "clipboard image exceeds maximum dimensions".to_owned(),
        ));
    }
    let raw_bytes = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    if raw_bytes > MAX_RAW_PIXEL_BYTES {
        return Err(WinPlatformError::PlatformCallFailed(
            "clipboard image pixel buffer exceeds safety limit".to_owned(),
        ));
    }

    let top_down = raw_height < 0;
    let rgba_image = match (bit_count, compression) {
        (32, BI_RGB | BI_BITFIELDS) => {
            decode_32bit_dib(dib, bi_size, width, height, top_down, compression, clr_used)?
        }
        (24, BI_RGB) => decode_24bit_dib(dib, bi_size, width, height, top_down, clr_used)?,
        _ => decode_bmp_fallback(dib, bi_size, bit_count, compression, clr_used)?,
    };

    let (w, h) = rgba_image.dimensions();
    let mut png_bytes = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut png_bytes, CompressionType::Fast, PngFilter::Sub);
    encoder
        .write_image(rgba_image.as_raw(), w, h, ColorType::Rgba8.into())
        .map_err(|err| WinPlatformError::PlatformCallFailed(format!("encode PNG: {err}")))?;
    drop(rgba_image);
    Ok((png_bytes, w, h))
}

/// Validates PNG header dimensions and pixel-buffer budget BEFORE decoding into RGBA8.
pub(crate) fn decode_png_rgba_checked(png: &[u8]) -> Result<(u32, u32, Vec<u8>), WinPlatformError> {
    let Some((hdr_w, hdr_h)) = png_dimensions(png) else {
        return Err(WinPlatformError::PlatformCallFailed(
            "invalid PNG header or dimensions out of range".to_owned(),
        ));
    };
    let expected_bytes = (hdr_w as usize)
        .checked_mul(hdr_h as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| {
            WinPlatformError::PlatformCallFailed("PNG pixel buffer size overflow".to_owned())
        })?;
    if expected_bytes > MAX_RAW_PIXEL_BYTES {
        return Err(WinPlatformError::PlatformCallFailed(
            "PNG pixel buffer exceeds safety limit".to_owned(),
        ));
    }

    let rgba_img = image::load_from_memory_with_format(png, ImageFormat::Png)
        .map_err(|err| WinPlatformError::PlatformCallFailed(format!("decode PNG: {err}")))?
        .into_rgba8();
    let (width, height) = rgba_img.dimensions();
    if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return Err(WinPlatformError::PlatformCallFailed(
            "PNG dimensions out of range".to_owned(),
        ));
    }
    let pixel_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| {
            WinPlatformError::PlatformCallFailed("PNG pixel buffer size overflow".to_owned())
        })?;
    if pixel_bytes > MAX_RAW_PIXEL_BYTES {
        return Err(WinPlatformError::PlatformCallFailed(
            "PNG pixel buffer exceeds safety limit".to_owned(),
        ));
    }
    Ok((width, height, rgba_img.into_raw()))
}

/// Returns total byte length (`BITMAPINFOHEADER` + 32-bit BGRA pixels) for a `CF_DIB` payload.
pub(crate) fn dib_byte_len(width: u32, height: u32) -> Result<usize, WinPlatformError> {
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .and_then(|bytes| bytes.checked_add(BITMAPINFOHEADER_SIZE))
        .ok_or_else(|| {
            WinPlatformError::PlatformCallFailed("DIB buffer size overflow".to_owned())
        })
}

/// Writes a 32-bit bottom-up `CF_DIB` (`BITMAPINFOHEADER` + BGRA pixels) directly into `dst`.
pub(crate) fn write_rgba_as_dib_into(width: u32, height: u32, rgba: &[u8], dst: &mut [u8]) {
    let pixel_bytes = (width as usize) * (height as usize) * 4;
    debug_assert_eq!(rgba.len(), pixel_bytes);
    debug_assert!(dst.len() >= BITMAPINFOHEADER_SIZE + pixel_bytes);

    let hdr = &mut dst[..BITMAPINFOHEADER_SIZE];
    hdr[0..4].copy_from_slice(&(BITMAPINFOHEADER_SIZE as u32).to_le_bytes());
    hdr[4..8].copy_from_slice(&(width as i32).to_le_bytes());
    hdr[8..12].copy_from_slice(&(height as i32).to_le_bytes());
    hdr[12..14].copy_from_slice(&1u16.to_le_bytes()); // biPlanes
    hdr[14..16].copy_from_slice(&32u16.to_le_bytes()); // biBitCount
    hdr[16..20].copy_from_slice(&BI_RGB.to_le_bytes());
    hdr[20..24].copy_from_slice(&(pixel_bytes as u32).to_le_bytes());
    hdr[24..28].copy_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    hdr[28..32].copy_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    hdr[32..36].copy_from_slice(&0u32.to_le_bytes()); // biClrUsed
    hdr[36..40].copy_from_slice(&0u32.to_le_bytes()); // biClrImportant

    let row_bytes = (width as usize) * 4;
    let dst_pixels = &mut dst[BITMAPINFOHEADER_SIZE..BITMAPINFOHEADER_SIZE + pixel_bytes];
    for (dst_y, src_y) in (0..height as usize).rev().enumerate() {
        let src_row = &rgba[src_y * row_bytes..(src_y + 1) * row_bytes];
        let dst_row = &mut dst_pixels[dst_y * row_bytes..(dst_y + 1) * row_bytes];
        for (src_px, dst_px) in src_row
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
        {
            *dst_px = [src_px[2], src_px[1], src_px[0], src_px[3]];
        }
    }
}

/// Decodes PNG bytes into a 32-bit bottom-up `CF_DIB` payload (`BITMAPINFOHEADER` + BGRA pixels).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn png_to_dib(png: &[u8]) -> Result<Vec<u8>, WinPlatformError> {
    let (width, height, rgba) = decode_png_rgba_checked(png)?;
    let total = dib_byte_len(width, height)?;
    let mut out = vec![0u8; total];
    write_rgba_as_dib_into(width, height, &rgba, &mut out);
    Ok(out)
}

fn decode_32bit_dib(
    dib: &[u8],
    bi_size: usize,
    width: u32,
    height: u32,
    top_down: bool,
    compression: u32,
    clr_used: usize,
) -> Result<RgbaImage, WinPlatformError> {
    let mut r_mask = 0x00FF_0000_u32;
    let mut g_mask = 0x0000_FF00_u32;
    let mut b_mask = 0x0000_00FF_u32;
    let mut a_mask = 0xFF00_0000_u32;
    let mut mask_bytes = 0usize;

    if compression == BI_BITFIELDS {
        let mask_base = if bi_size == BITMAPINFOHEADER_SIZE {
            mask_bytes = 12;
            BITMAPINFOHEADER_SIZE
        } else {
            BITMAPINFOHEADER_SIZE
        };
        if dib.len() >= mask_base + 12 {
            r_mask = read_u32_le(dib, mask_base)?;
            g_mask = read_u32_le(dib, mask_base + 4)?;
            b_mask = read_u32_le(dib, mask_base + 8)?;
            // 40-byte BITMAPINFOHEADER + 12B masks and 52-byte BITMAPV2INFOHEADER only define
            // RGB masks; alpha mask only exists starting at 56-byte BITMAPV3INFOHEADER / V4 / V5.
            a_mask = if bi_size >= 56 && dib.len() >= 56 {
                read_u32_le(dib, 52)?
            } else {
                0
            };
        }
    }

    let pixel_offset = bi_size
        .saturating_add(mask_bytes)
        .saturating_add(clr_used.saturating_mul(4));
    let row_bytes = (width as usize) * 4;
    let needed = pixel_offset.saturating_add(row_bytes.saturating_mul(height as usize));
    if dib.len() < needed {
        return Err(WinPlatformError::PlatformCallFailed(
            "32-bit DIB pixel buffer truncated".to_owned(),
        ));
    }

    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    let mut any_non_zero_alpha = false;
    let is_plain_bgra = compression == BI_RGB
        || (r_mask == 0x00FF_0000
            && g_mask == 0x0000_FF00
            && b_mask == 0x0000_00FF
            && a_mask == 0xFF00_0000);

    if is_plain_bgra {
        for y in 0..height as usize {
            let src_y = if top_down {
                y
            } else {
                (height as usize) - 1 - y
            };
            let src_row =
                &dib[pixel_offset + src_y * row_bytes..pixel_offset + (src_y + 1) * row_bytes];
            let dst_row = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
            for (src, dst) in src_row
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
            {
                let a = src[3];
                if a != 0 {
                    any_non_zero_alpha = true;
                }
                *dst = [src[2], src[1], src[0], a];
            }
        }
    } else {
        let r_spec = MaskSpec::new(r_mask);
        let g_spec = MaskSpec::new(g_mask);
        let b_spec = MaskSpec::new(b_mask);
        let a_spec = (a_mask != 0).then(|| MaskSpec::new(a_mask));
        for y in 0..height as usize {
            let src_y = if top_down {
                y
            } else {
                (height as usize) - 1 - y
            };
            let src_row =
                &dib[pixel_offset + src_y * row_bytes..pixel_offset + (src_y + 1) * row_bytes];
            let dst_row = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
            for (src, dst) in src_row
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
            {
                let word = u32::from_le_bytes(*src);
                let a = a_spec.map_or(u8::MAX, |spec| spec.extract(word));
                if a != 0 {
                    any_non_zero_alpha = true;
                }
                *dst = [
                    r_spec.extract(word),
                    g_spec.extract(word),
                    b_spec.extract(word),
                    a,
                ];
            }
        }
    }

    if !any_non_zero_alpha {
        for px in rgba.as_chunks_mut::<4>().0 {
            px[3] = u8::MAX;
        }
    }

    RgbaImage::from_raw(width, height, rgba).ok_or_else(|| {
        WinPlatformError::PlatformCallFailed(
            "failed to construct RGBA image from 32-bit DIB".into(),
        )
    })
}

fn decode_24bit_dib(
    dib: &[u8],
    bi_size: usize,
    width: u32,
    height: u32,
    top_down: bool,
    clr_used: usize,
) -> Result<RgbaImage, WinPlatformError> {
    let pixel_offset = bi_size.saturating_add(clr_used.saturating_mul(4));
    let src_stride = ((width as usize) * 3 + 3) & !3;
    let needed = pixel_offset.saturating_add(src_stride.saturating_mul(height as usize));
    if dib.len() < needed {
        return Err(WinPlatformError::PlatformCallFailed(
            "24-bit DIB pixel buffer truncated".to_owned(),
        ));
    }

    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    let dst_stride = (width as usize) * 4;
    for y in 0..height as usize {
        let src_y = if top_down {
            y
        } else {
            (height as usize) - 1 - y
        };
        let src_row = &dib[pixel_offset + src_y * src_stride
            ..pixel_offset + src_y * src_stride + (width as usize) * 3];
        let dst_row = &mut rgba[y * dst_stride..(y + 1) * dst_stride];
        for (x, bgr) in src_row.as_chunks::<3>().0.iter().enumerate() {
            let dst = x * 4;
            dst_row[dst] = bgr[2];
            dst_row[dst + 1] = bgr[1];
            dst_row[dst + 2] = bgr[0];
            dst_row[dst + 3] = u8::MAX;
        }
    }

    RgbaImage::from_raw(width, height, rgba).ok_or_else(|| {
        WinPlatformError::PlatformCallFailed(
            "failed to construct RGBA image from 24-bit DIB".into(),
        )
    })
}

fn decode_bmp_fallback(
    dib: &[u8],
    bi_size: usize,
    bit_count: u16,
    compression: u32,
    clr_used: usize,
) -> Result<RgbaImage, WinPlatformError> {
    let palette_entries = if clr_used > 0 {
        clr_used
    } else if bit_count <= 8 {
        1usize << bit_count
    } else {
        0
    };
    let mask_bytes = if bi_size == BITMAPINFOHEADER_SIZE && compression == BI_BITFIELDS {
        12
    } else {
        0
    };
    let pixel_offset = BITMAPFILEHEADER_SIZE + bi_size + mask_bytes + palette_entries * 4;
    let total_size = BITMAPFILEHEADER_SIZE + dib.len();

    let mut bmp = Vec::with_capacity(total_size);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&(total_size as u32).to_le_bytes());
    bmp.extend_from_slice(&0u16.to_le_bytes());
    bmp.extend_from_slice(&0u16.to_le_bytes());
    bmp.extend_from_slice(&(pixel_offset as u32).to_le_bytes());
    bmp.extend_from_slice(dib);

    image::load_from_memory_with_format(&bmp, ImageFormat::Bmp)
        .map(|img| img.to_rgba8())
        .map_err(|err| WinPlatformError::PlatformCallFailed(format!("decode DIB fallback: {err}")))
}

#[derive(Clone, Copy)]
struct MaskSpec {
    mask: u32,
    shift: u32,
    max_val: u32,
}

impl MaskSpec {
    fn new(mask: u32) -> Self {
        if mask == 0 {
            return Self {
                mask: 0,
                shift: 0,
                max_val: 0,
            };
        }
        let shift = mask.trailing_zeros();
        let max_val = mask >> shift;
        Self {
            mask,
            shift,
            max_val,
        }
    }

    #[inline]
    fn extract(self, word: u32) -> u8 {
        if self.max_val == 0 {
            return 0;
        }
        let raw = (word & self.mask) >> self.shift;
        if self.max_val == 255 {
            raw as u8
        } else {
            ((u64::from(raw) * 255 + u64::from(self.max_val) / 2) / u64::from(self.max_val)) as u8
        }
    }
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Result<u16, WinPlatformError> {
    let slice: [u8; 2] = bytes
        .get(offset..offset + 2)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| WinPlatformError::PlatformCallFailed("unexpected EOF in DIB".to_owned()))?;
    Ok(u16::from_le_bytes(slice))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, WinPlatformError> {
    let slice: [u8; 4] = bytes
        .get(offset..offset + 4)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| WinPlatformError::PlatformCallFailed("unexpected EOF in DIB".to_owned()))?;
    Ok(u32::from_le_bytes(slice))
}

fn read_i32_le(bytes: &[u8], offset: usize) -> Result<i32, WinPlatformError> {
    let slice: [u8; 4] = bytes
        .get(offset..offset + 4)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| WinPlatformError::PlatformCallFailed("unexpected EOF in DIB".to_owned()))?;
    Ok(i32::from_le_bytes(slice))
}

#[cfg(test)]
#[path = "../../../tests/win_platform/dib_png_tests.rs"]
mod tests;
