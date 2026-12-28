use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::io::Cursor;
use std::sync::Arc;

use gpui_kit::{App, Image, ImageFormat, ImageSource, RenderImage, Window};
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::imageops::FilterType;
use image::{
    ColorType, DynamicImage, Frame, ImageDecoder as _, ImageEncoder as _,
    ImageFormat as DecodeFormat,
};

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

/// Decoded image payload ready to commit into [`ImageCache`] on the UI thread.
pub(crate) enum DecodedImage {
    /// Pre-decoded BGRA [`RenderImage`] (zero PNG re-encode and zero GPUI asset double-decode).
    Render {
        image: Arc<RenderImage>,
        est_bytes: usize,
    },
    /// Encoded image fallback for formats without an enabled software decoder (e.g. GIF/ICO/TIFF).
    Encoded {
        format: ImageFormat,
        bytes: Vec<u8>,
        est_bytes: usize,
    },
}

/// GPU-renderable cached image handle supporting explicit D3D11 sprite-atlas release.
#[derive(Clone)]
pub(crate) enum CachedImage {
    Render(Arc<RenderImage>),
    Asset(Arc<Image>),
}

impl CachedImage {
    /// Converts this cached entry into a GPUI [`ImageSource`] with zero byte copies.
    pub(crate) fn to_source(&self) -> ImageSource {
        match self {
            Self::Render(img) => ImageSource::Render(img.clone()),
            Self::Asset(img) => ImageSource::Image(img.clone()),
        }
    }

    fn release(&self, window: Option<&mut Window>, cx: &mut App) {
        match self {
            Self::Render(img) => cx.drop_image(img.clone(), window),
            Self::Asset(img) => img.clone().remove_asset(cx),
        }
    }
}

/// Decodes raster image bytes directly into a GPUI BGRA [`RenderImage`] on a background thread,
/// downsampling in-place when either dimension exceeds `max_side_px`.
///
/// Avoids re-encoding resized RGBA back to PNG and eliminates GPUI's second decode pass,
/// while allowing immediate GPU VRAM reclamation via `cx.drop_image`.
pub(crate) fn decode_to_render_image(
    format: ImageFormat,
    bytes: &[u8],
    max_side_px: u32,
) -> Option<DecodedImage> {
    if bytes.is_empty() {
        return None;
    }
    let decode_fmt = match format {
        ImageFormat::Png => DecodeFormat::Png,
        ImageFormat::Bmp => DecodeFormat::Bmp,
        ImageFormat::Jpeg => DecodeFormat::Jpeg,
        ImageFormat::Webp => DecodeFormat::WebP,
        _ => {
            return Some(DecodedImage::Encoded {
                format,
                est_bytes: bytes.len().saturating_mul(4),
                bytes: bytes.to_vec(),
            });
        }
    };

    let mut decoder = image::ImageReader::with_format(Cursor::new(bytes), decode_fmt)
        .into_decoder()
        .ok()?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orient) = orientation {
        img.apply_orientation(orient);
    }

    if max_side_px > 0 && (img.width() > max_side_px || img.height() > max_side_px) {
        img = img.resize(max_side_px, max_side_px, FilterType::Triangle);
    }

    let mut data = img.into_rgba8();
    let est_bytes = (data.width() as usize)
        .saturating_mul(data.height() as usize)
        .saturating_mul(4);
    if est_bytes == 0 {
        return None;
    }
    // GPUI RenderImage expects premultiplied/straight BGRA byte order.
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let render_image = Arc::new(RenderImage::new(vec![Frame::new(data)]));
    Some(DecodedImage::Render {
        image: render_image,
        est_bytes,
    })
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

enum CacheState {
    Loading,
    Ready {
        image: CachedImage,
        est_bytes: usize,
    },
    Failed,
}

struct CacheEntry {
    state: CacheState,
    last_used: u64,
}

/// Generic bounded LRU GPU image cache with O(1) allocation-free hits and explicit VRAM release.
pub(crate) struct ImageCache<K> {
    entries: HashMap<K, CacheEntry>,
    access_tick: u64,
    max_entries: usize,
    max_est_bytes: usize,
    current_est_bytes: usize,
}

impl<K> ImageCache<K>
where
    K: Eq + Hash + Clone,
{
    /// Creates an empty cache bounded by both entry count and estimated RGBA VRAM bytes.
    pub(crate) fn new(max_entries: usize, max_est_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            access_tick: 0,
            max_entries: max_entries.max(1),
            max_est_bytes: max_est_bytes.max(1024),
            current_est_bytes: 0,
        }
    }

    /// Maximum number of entries retained before LRU eviction triggers.
    pub(crate) const fn max_entries(&self) -> usize {
        self.max_entries
    }

    /// Returns a ready GPU-backed image for `key` if loaded, refreshing its LRU tick in O(1)
    /// without allocating a cloned key or scanning a `VecDeque`.
    pub(crate) fn get<Q>(&mut self, key: &Q) -> Option<CachedImage>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let entry = self.entries.get_mut(key)?;
        if let CacheState::Ready { image, .. } = &entry.state {
            self.access_tick = self.access_tick.wrapping_add(1);
            entry.last_used = self.access_tick;
            Some(image.clone())
        } else {
            None
        }
    }

    /// Returns `true` if `key` already has an entry (loading, ready, or failed).
    pub(crate) fn contains<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.entries.contains_key(key)
    }

    /// Marks `key` as currently loading on a background thread.
    pub(crate) fn mark_loading(&mut self, key: K) {
        if self.entries.contains_key(&key) {
            return;
        }
        let tick = self.next_tick();
        self.entries.insert(
            key,
            CacheEntry {
                state: CacheState::Loading,
                last_used: tick,
            },
        );
    }

    /// Commits a decoded image payload for `key`, evicting oldest non-loading entries if over budget.
    pub(crate) fn commit(&mut self, key: K, result: Option<DecodedImage>, cx: &mut App) {
        if !matches!(
            self.entries.get(&key),
            Some(CacheEntry {
                state: CacheState::Loading,
                ..
            })
        ) {
            return;
        }
        let tick = self.next_tick();
        match result {
            Some(DecodedImage::Render { image, est_bytes }) => {
                self.entries.insert(
                    key,
                    CacheEntry {
                        state: CacheState::Ready {
                            image: CachedImage::Render(image),
                            est_bytes,
                        },
                        last_used: tick,
                    },
                );
                self.current_est_bytes = self.current_est_bytes.saturating_add(est_bytes);
                self.evict_over_budget(cx);
            }
            Some(DecodedImage::Encoded {
                format,
                bytes,
                est_bytes,
            }) if !bytes.is_empty() => {
                let image = Arc::new(Image::from_bytes(format, bytes));
                self.entries.insert(
                    key,
                    CacheEntry {
                        state: CacheState::Ready {
                            image: CachedImage::Asset(image),
                            est_bytes,
                        },
                        last_used: tick,
                    },
                );
                self.current_est_bytes = self.current_est_bytes.saturating_add(est_bytes);
                self.evict_over_budget(cx);
            }
            _ => {
                self.entries.insert(
                    key,
                    CacheEntry {
                        state: CacheState::Failed,
                        last_used: tick,
                    },
                );
                self.evict_over_budget(cx);
            }
        }
    }

    /// Evicts cached entries whose keys are no longer in `active`, releasing GPU textures.
    pub(crate) fn prune_unused(&mut self, active: &HashSet<K>, cx: &mut App) {
        let stale: Vec<K> = self
            .entries
            .keys()
            .filter(|key| !active.contains(*key))
            .cloned()
            .collect();
        for key in stale {
            self.remove_entry(&key, None, cx);
        }
    }

    /// Drops all cached textures immediately, explicitly releasing D3D11 sprite-atlas VRAM.
    pub(crate) fn clear(&mut self, mut window: Option<&mut Window>, cx: &mut App) {
        for (_, entry) in self.entries.drain() {
            if let CacheState::Ready { image, .. } = entry.state {
                image.release(window.as_deref_mut(), cx);
            }
        }
        self.current_est_bytes = 0;
    }

    fn next_tick(&mut self) -> u64 {
        self.access_tick = self.access_tick.wrapping_add(1);
        self.access_tick
    }

    fn remove_entry(&mut self, key: &K, window: Option<&mut Window>, cx: &mut App) {
        if let Some(CacheEntry {
            state: CacheState::Ready { image, est_bytes },
            ..
        }) = self.entries.remove(key)
        {
            self.current_est_bytes = self.current_est_bytes.saturating_sub(est_bytes);
            image.release(window, cx);
        }
    }

    fn evict_over_budget(&mut self, cx: &mut App) {
        while self.entries.len() > self.max_entries || self.current_est_bytes > self.max_est_bytes {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, entry)| !matches!(entry.state, CacheState::Loading))
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(k, _)| k.clone());
            let Some(victim) = oldest else {
                break;
            };
            self.remove_entry(&victim, None, cx);
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/app/ui/image_cache_tests.rs"]
mod tests;
