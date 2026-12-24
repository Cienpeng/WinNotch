use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::{ImageFormat, ImageReader};

use crate::StickerError;

/// Default maximum long-edge size (logical px) when spawning a sticker floating window.
pub const STICKER_DEFAULT_MAX_EDGE: f32 = 480.0;
/// Minimum edge length floor (logical px) for floating sticker windows.
pub const STICKER_MIN_EDGE: f32 = 120.0;
/// Maximum long-edge size (logical px) when zooming a floating sticker window.
pub const STICKER_MAX_ZOOM_EDGE: f32 = 1200.0;

/// Supported image source for a sticker item.
///
/// Local files are referenced in place (zero copy); clipboard screenshots stay in memory only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StickerSource {
    /// Original local file path (never copied or deleted by Sticker Board).
    FilePath(PathBuf),
    /// In-memory PNG screenshot pasted from clipboard (never written to disk).
    MemoryPng(Arc<Vec<u8>>),
}

/// One item displayed inside the sidebar Sticker Board (`贴图板`) grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StickerItem {
    pub id: String,
    pub source: StickerSource,
    pub width: u32,
    pub height: u32,
    pub created_at: u64,
}

impl StickerItem {
    /// Returns the display label (file name for local paths, or `"剪贴板截图"` for memory PNGs).
    pub fn label(&self) -> String {
        match &self.source {
            StickerSource::FilePath(path) => path
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("图片")
                .to_owned(),
            StickerSource::MemoryPng(_) => "剪贴板截图".to_owned(),
        }
    }

    /// Returns the local file path if this item references a file on disk.
    pub fn file_path(&self) -> Option<&Path> {
        match &self.source {
            StickerSource::FilePath(path) => Some(path.as_path()),
            StickerSource::MemoryPng(_) => None,
        }
    }

    /// Returns `true` if the backing source is currently accessible (always `true` for memory PNGs).
    pub fn exists(&self) -> bool {
        match &self.source {
            StickerSource::FilePath(path) => path.is_file(),
            StickerSource::MemoryPng(_) => true,
        }
    }

    /// Returns a compact resolution label such as `"1920×1080"`.
    pub fn resolution_label(&self) -> String {
        format!("{}×{}", self.width, self.height)
    }
}

/// Returns `true` when `path` carries a supported raster image extension.
pub fn is_supported_image_path(path: &Path) -> bool {
    format_from_extension(path).is_some()
}

/// Reads `(width, height)` from an image file header without decoding pixel data.
pub fn read_image_dimensions_from_path(path: &Path) -> Result<(u32, u32), StickerError> {
    let ext_format = format_from_extension(path).ok_or(StickerError::UnsupportedFormat)?;
    let guessed = ImageReader::open(path)?
        .with_guessed_format()
        .map_err(|err| StickerError::Image(err.to_string()))?
        .into_dimensions();

    let (w, h) = match guessed {
        Ok(dims) => dims,
        Err(_) => {
            let mut reader = ImageReader::open(path)?;
            reader.set_format(ext_format);
            reader
                .into_dimensions()
                .map_err(|err| StickerError::Image(err.to_string()))?
        }
    };
    validate_dimensions(w, h)
}

/// Reads `(width, height)` from PNG bytes without decoding pixel data.
pub fn read_png_dimensions(bytes: &[u8]) -> Result<(u32, u32), StickerError> {
    if bytes.is_empty() {
        return Err(StickerError::Image("empty PNG payload".to_owned()));
    }
    let (w, h) = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png)
        .into_dimensions()
        .map_err(|err| StickerError::Image(err.to_string()))?;
    validate_dimensions(w, h)
}

/// Computes the initial floating window size `(width, height)` preserving aspect ratio.
///
/// Scales down when the longer edge exceeds `max_edge`, and enforces a minimum edge floor of
/// [`STICKER_MIN_EDGE`] (`120.0`) while clamping extreme aspect ratios to `max_edge`.
pub fn compute_initial_window_size(img_w: u32, img_h: u32, max_edge: f32) -> (f32, f32) {
    let max_e = max_edge.max(STICKER_MIN_EDGE);
    let w = img_w.max(1) as f32;
    let h = img_h.max(1) as f32;
    let long = w.max(h);
    let short = w.min(h);

    let scale = if long > max_e {
        max_e / long
    } else if short < STICKER_MIN_EDGE {
        (STICKER_MIN_EDGE / short).min(max_e / long)
    } else {
        1.0
    };

    let out_w = (w * scale).round().clamp(STICKER_MIN_EDGE, max_e);
    let out_h = (h * scale).round().clamp(STICKER_MIN_EDGE, max_e);
    (out_w, out_h)
}

/// Scales `(img_w, img_h)` so the longer edge matches `target_long_edge` clamped to `min_edge..=max_edge`.
pub fn compute_scaled_window_size(
    img_w: u32,
    img_h: u32,
    target_long_edge: f32,
    min_edge: f32,
    max_edge: f32,
) -> (f32, f32) {
    let lo = min_edge.max(1.0);
    let hi = max_edge.max(lo);
    let w = img_w.max(1) as f32;
    let h = img_h.max(1) as f32;
    let long = w.max(h);
    let clamped_long = target_long_edge.clamp(lo, hi);
    let scale = clamped_long / long;
    let out_w = (w * scale).round().max(1.0);
    let out_h = (h * scale).round().max(1.0);
    (out_w, out_h)
}

fn validate_dimensions(width: u32, height: u32) -> Result<(u32, u32), StickerError> {
    if width == 0 || height == 0 {
        return Err(StickerError::Image("image has zero dimensions".to_owned()));
    }
    Ok((width, height))
}

fn format_from_extension(path: &Path) -> Option<ImageFormat> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some(ImageFormat::Png),
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "webp" => Some(ImageFormat::WebP),
        "bmp" => Some(ImageFormat::Bmp),
        _ => None,
    }
}
