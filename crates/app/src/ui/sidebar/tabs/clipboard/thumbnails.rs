use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clipboard::{ClipboardItem, ContentKind};
use gpui_kit::{App, AsyncApp, Context, Image, ImageFormat};

use crate::ui::image_cache::{ImageCache, detect_image_format, downsample_if_needed};

use super::ClipboardTabView;

const MAX_CLIPBOARD_THUMBNAIL_BYTES: u64 = 16 * 1024 * 1024;
/// 2× DPI cap for the 92px-tall clipboard image preview slot.
const CLIPBOARD_THUMB_MAX_SIDE_PX: u32 = 320;
const MAX_CACHED_ENTRIES: usize = 48;
const MAX_CACHED_BYTES: usize = 24 * 1024 * 1024;
const BATCH_SIZE: usize = 4;

pub(super) type DecodedPngThumbnail = (PathBuf, Option<(ImageFormat, Vec<u8>)>);

/// Bounded LRU path-keyed cache for downsampled clipboard image previews.
pub(super) struct ThumbnailCache {
    inner: ImageCache,
}

impl Default for ThumbnailCache {
    fn default() -> Self {
        Self {
            inner: ImageCache::new(MAX_CACHED_ENTRIES, MAX_CACHED_BYTES),
        }
    }
}

impl ThumbnailCache {
    /// Returns a GPU-backed thumbnail image for `path` if loaded.
    pub(super) fn get(&mut self, path: &Path) -> Option<Arc<Image>> {
        self.inner.get(path)
    }

    /// Evicts cached textures that are no longer referenced in the current result list.
    pub(super) fn prune_unused(&mut self, active: &HashSet<PathBuf>, cx: &mut App) {
        self.inner.prune_unused(active, cx);
    }

    /// Drops all cached thumbnail textures immediately (e.g. when sidebar hides).
    pub(super) fn clear(&mut self, cx: &mut App) {
        self.inner.clear(cx);
    }

    /// Queues streaming background reads for image clipboard items not yet present in cache.
    pub(super) fn ensure_loaded(
        &mut self,
        items: &[ClipboardItem],
        cx: &mut Context<ClipboardTabView>,
    ) {
        let to_load: Vec<PathBuf> = items
            .iter()
            .filter(|item| item.kind == ContentKind::Image)
            .filter_map(|item| item.image_path.as_ref())
            .filter(|path| !self.inner.contains(path))
            .cloned()
            .collect();

        if to_load.is_empty() {
            return;
        }
        for path in &to_load {
            self.inner.mark_loading(path.clone());
        }

        cx.spawn(async move |this, cx: &mut AsyncApp| {
            for chunk in to_load.chunks(BATCH_SIZE) {
                let batch = chunk.to_vec();
                let loaded: Vec<DecodedPngThumbnail> = cx
                    .background_executor()
                    .spawn(async move {
                        batch
                            .into_iter()
                            .map(|path| {
                                let decoded = read_downsampled_png(&path);
                                (path, decoded)
                            })
                            .collect()
                    })
                    .await;

                if this
                    .update(cx, |view, cx| {
                        view.apply_loaded_thumbnails(loaded, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// Commits loaded PNG buffers into GPUI textures.
    pub(super) fn apply_loaded(&mut self, loaded: Vec<DecodedPngThumbnail>, cx: &mut App) {
        for (path, result) in loaded {
            self.inner.commit(path, result, cx);
        }
    }
}

fn read_downsampled_png(path: &Path) -> Option<(ImageFormat, Vec<u8>)> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > MAX_CLIPBOARD_THUMBNAIL_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let format = detect_image_format(&bytes)?;
    if format != ImageFormat::Png {
        return None;
    }
    let (fmt, compact) = downsample_if_needed(format, bytes, CLIPBOARD_THUMB_MAX_SIDE_PX);
    (!compact.is_empty()).then_some((fmt, compact))
}
