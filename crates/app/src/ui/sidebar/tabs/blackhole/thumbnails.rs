use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use blackhole::StashedFile;
use gpui_kit::{App, AsyncApp, Context, Image, ImageFormat};

use crate::ui::image_cache::{ImageCache, detect_image_format, downsample_if_needed};

use super::BlackholeTabView;

/// Skip thumbnail decoding above 8 MiB and fall back to a crisp icon.
const MAX_THUMBNAIL_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// 2× DPI cap for the 38×38px blackhole preview slot.
const BLACKHOLE_THUMB_MAX_SIDE_PX: u32 = 128;
const MAX_CACHED_ENTRIES: usize = 64;
const MAX_CACHED_BYTES: usize = 16 * 1024 * 1024;
const BATCH_SIZE: usize = 4;

pub(super) type DecodedThumbnail = (PathBuf, Option<(ImageFormat, Vec<u8>)>);

/// Bounded LRU path-keyed thumbnail cache backed by background downsampling.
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
    /// Returns a ready GPU-backed thumbnail image for `path`, if loaded.
    pub(super) fn get(&mut self, path: &Path) -> Option<Arc<Image>> {
        self.inner.get(path)
    }

    /// Evicts cached textures whose paths are no longer present in the stashed file list.
    pub(super) fn prune_unused(&mut self, active: &HashSet<PathBuf>, cx: &mut App) {
        self.inner.prune_unused(active, cx);
    }

    /// Drops all cached thumbnail textures immediately.
    pub(super) fn clear(&mut self, cx: &mut App) {
        self.inner.clear(cx);
    }

    /// Queues streaming background reads for previewable image files not yet in the cache.
    pub(super) fn ensure_loaded(
        &mut self,
        files: &[StashedFile],
        cx: &mut Context<BlackholeTabView>,
    ) {
        let to_load: Vec<PathBuf> = files
            .iter()
            .filter(|file| {
                file.is_previewable_image()
                    && file.size_bytes > 0
                    && file.size_bytes <= MAX_THUMBNAIL_FILE_BYTES
                    && !self.inner.contains(&file.path)
            })
            .map(|file| file.path.clone())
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
                let loaded: Vec<DecodedThumbnail> = cx
                    .background_executor()
                    .spawn(async move {
                        batch
                            .into_iter()
                            .map(|path| {
                                let decoded = load_downsampled_thumbnail(&path);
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

    /// Commits background-decoded image buffers into GPUI textures.
    pub(super) fn apply_loaded(&mut self, loaded: Vec<DecodedThumbnail>, cx: &mut App) {
        for (path, result) in loaded {
            self.inner.commit(path, result, cx);
        }
    }
}

fn load_downsampled_thumbnail(path: &Path) -> Option<(ImageFormat, Vec<u8>)> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > MAX_THUMBNAIL_FILE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let format = detect_image_format(&bytes)?;
    let (fmt, compact) = downsample_if_needed(format, bytes, BLACKHOLE_THUMB_MAX_SIDE_PX);
    (!compact.is_empty()).then_some((fmt, compact))
}
