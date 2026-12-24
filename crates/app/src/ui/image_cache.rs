use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{App, Image, ImageFormat};
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::imageops::FilterType;
use image::{ColorType, ImageEncoder as _, ImageFormat as DecodeFormat};

/// Sniffs common encoded image formats from raw magic bytes.
pub(crate) fn detect_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageFormat::Webp)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(ImageFormat::Gif)
    } else if bytes.starts_with(b"BM") {
        Some(ImageFormat::Bmp)
    } else if bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        Some(ImageFormat::Ico)
    } else if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        Some(ImageFormat::Tiff)
    } else {
        None
    }
}

/// Downsamples PNG/BMP/JPEG/WebP bytes whose largest dimension exceeds `max_side_px` and
/// re-encodes them as compact fast-compressed PNGs to bound GPU texture VRAM usage.
///
/// Formats without an enabled software decoder (e.g., GIF/ICO/TIFF) are returned unchanged.
pub(crate) fn downsample_if_needed(
    format: ImageFormat,
    bytes: Vec<u8>,
    max_side_px: u32,
) -> (ImageFormat, Vec<u8>) {
    if max_side_px == 0 {
        return (format, bytes);
    }
    let decode_fmt = match format {
        ImageFormat::Png => DecodeFormat::Png,
        ImageFormat::Bmp => DecodeFormat::Bmp,
        ImageFormat::Jpeg => DecodeFormat::Jpeg,
        ImageFormat::Webp => DecodeFormat::WebP,
        _ => return (format, bytes),
    };

    // Fast path: peek dimensions from header when possible to skip decoding small images.
    let reader = image::ImageReader::with_format(Cursor::new(&bytes), decode_fmt);
    if let Ok((w, h)) = reader.into_dimensions()
        && w <= max_side_px
        && h <= max_side_px
    {
        return (format, bytes);
    }

    let Ok(img) = image::load_from_memory_with_format(&bytes, decode_fmt) else {
        return (format, bytes);
    };
    let (w, h) = (img.width(), img.height());
    if w <= max_side_px && h <= max_side_px {
        return (format, bytes);
    }
    drop(bytes);

    let resized = img.resize(max_side_px, max_side_px, FilterType::Triangle);
    drop(img);
    let rgba = resized.to_rgba8();
    let (rw, rh) = rgba.dimensions();

    let mut out = Vec::new();
    let encoder = PngEncoder::new_with_quality(&mut out, CompressionType::Fast, PngFilter::Sub);
    if encoder
        .write_image(rgba.as_raw(), rw, rh, ColorType::Rgba8.into())
        .is_ok()
    {
        (ImageFormat::Png, out)
    } else {
        (ImageFormat::Png, Vec::new())
    }
}

/// Estimates uncompressed RGBA texture bytes for a decoded thumbnail payload.
fn estimate_entry_bytes(format: ImageFormat, bytes: &[u8]) -> usize {
    let decode_fmt = match format {
        ImageFormat::Png => Some(DecodeFormat::Png),
        ImageFormat::Bmp => Some(DecodeFormat::Bmp),
        ImageFormat::Jpeg => Some(DecodeFormat::Jpeg),
        ImageFormat::Webp => Some(DecodeFormat::WebP),
        _ => None,
    };
    if let Some(fmt) = decode_fmt
        && let Ok((w, h)) =
            image::ImageReader::with_format(Cursor::new(bytes), fmt).into_dimensions()
    {
        return (w as usize)
            .saturating_mul(h as usize)
            .saturating_mul(4)
            .max(bytes.len());
    }
    bytes.len().saturating_mul(4)
}

enum CacheEntry {
    Loading,
    Ready { image: Arc<Image>, est_bytes: usize },
    Failed,
}

/// Bounded LRU path-keyed GPU image cache that releases evicted textures via `remove_asset`.
pub(crate) struct ImageCache {
    entries: HashMap<PathBuf, CacheEntry>,
    lru_order: VecDeque<PathBuf>,
    max_entries: usize,
    max_est_bytes: usize,
    current_est_bytes: usize,
}

impl ImageCache {
    /// Creates an empty cache bounded by both entry count and estimated RGBA VRAM bytes.
    pub(crate) fn new(max_entries: usize, max_est_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            lru_order: VecDeque::new(),
            max_entries: max_entries.max(1),
            max_est_bytes: max_est_bytes.max(1024),
            current_est_bytes: 0,
        }
    }

    /// Returns a ready GPU-backed image for `path` if loaded, refreshing its LRU recency.
    pub(crate) fn get(&mut self, path: &Path) -> Option<Arc<Image>> {
        match self.entries.get(path) {
            Some(CacheEntry::Ready { image, .. }) => {
                let image = image.clone();
                self.touch_lru(path);
                Some(image)
            }
            _ => None,
        }
    }

    /// Returns `true` if `path` already has an entry (loading, ready, or failed).
    pub(crate) fn contains(&self, path: &Path) -> bool {
        self.entries.contains_key(path)
    }

    /// Marks `path` as currently loading on a background thread.
    pub(crate) fn mark_loading(&mut self, path: PathBuf) {
        if self.entries.contains_key(&path) {
            return;
        }
        self.entries.insert(path.clone(), CacheEntry::Loading);
        self.touch_lru(&path);
    }

    /// Commits a decoded `(format, bytes)` payload for `path`, evicting oldest entries if needed.
    pub(crate) fn commit(
        &mut self,
        path: PathBuf,
        result: Option<(ImageFormat, Vec<u8>)>,
        cx: &mut App,
    ) {
        if !matches!(self.entries.get(&path), Some(CacheEntry::Loading)) {
            return;
        }
        match result {
            Some((format, bytes)) if !bytes.is_empty() => {
                let est_bytes = estimate_entry_bytes(format, &bytes);
                let image = Arc::new(Image::from_bytes(format, bytes));
                self.entries
                    .insert(path.clone(), CacheEntry::Ready { image, est_bytes });
                self.current_est_bytes = self.current_est_bytes.saturating_add(est_bytes);
                self.touch_lru(&path);
                self.evict_over_budget(cx);
            }
            _ => {
                self.entries.insert(path.clone(), CacheEntry::Failed);
                self.touch_lru(&path);
                self.evict_over_budget(cx);
            }
        }
    }

    /// Evicts cached entries whose paths are no longer in `active`, releasing GPU assets.
    pub(crate) fn prune_unused(&mut self, active: &HashSet<PathBuf>, cx: &mut App) {
        let stale: Vec<PathBuf> = self
            .entries
            .keys()
            .filter(|path| !active.contains(*path))
            .cloned()
            .collect();
        for path in stale {
            self.remove_entry(&path, cx);
        }
        self.lru_order
            .retain(|path| self.entries.contains_key(path));
    }

    /// Drops all cached textures and releases their GPUI assets immediately.
    pub(crate) fn clear(&mut self, cx: &mut App) {
        for (_, entry) in self.entries.drain() {
            if let CacheEntry::Ready { image, .. } = entry {
                image.remove_asset(cx);
            }
        }
        self.lru_order.clear();
        self.current_est_bytes = 0;
    }

    fn touch_lru(&mut self, path: &Path) {
        if self.lru_order.back().map(PathBuf::as_path) == Some(path) {
            return;
        }
        self.lru_order.retain(|p| p.as_path() != path);
        self.lru_order.push_back(path.to_path_buf());
    }

    fn remove_entry(&mut self, path: &Path, cx: &mut App) {
        if let Some(CacheEntry::Ready { image, est_bytes }) = self.entries.remove(path) {
            self.current_est_bytes = self.current_est_bytes.saturating_sub(est_bytes);
            image.remove_asset(cx);
        }
    }

    fn evict_over_budget(&mut self, cx: &mut App) {
        let mut skipped_loading = 0usize;
        while self.entries.len() > self.max_entries || self.current_est_bytes > self.max_est_bytes {
            let Some(oldest) = self.lru_order.pop_front() else {
                break;
            };
            // Don't drop in-flight entries out from under active loads.
            if matches!(self.entries.get(&oldest), Some(CacheEntry::Loading)) {
                self.lru_order.push_back(oldest);
                skipped_loading += 1;
                if skipped_loading >= self.lru_order.len() {
                    break;
                }
                continue;
            }
            skipped_loading = 0;
            self.remove_entry(&oldest, cx);
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/app/ui/image_cache_tests.rs"]
mod tests;
