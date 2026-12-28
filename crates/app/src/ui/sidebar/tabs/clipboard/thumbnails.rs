use std::collections::HashSet;
use std::path::{Path, PathBuf};

use clipboard::{ClipboardItem, ContentKind};
use gpui_kit::{App, AsyncApp, Context, ImageFormat, Task, Window};

use crate::ui::image_cache::{
    CachedImage, DecodedImage, ImageCache, decode_to_render_image, detect_image_format,
};

use super::ClipboardTabView;

const MAX_CLIPBOARD_THUMBNAIL_BYTES: u64 = 16 * 1024 * 1024;
/// 2× DPI cap for the 92px-tall clipboard image preview slot.
const CLIPBOARD_THUMB_MAX_SIDE_PX: u32 = 320;
const MAX_CACHED_ENTRIES: usize = 48;
const MAX_CACHED_BYTES: usize = 24 * 1024 * 1024;
const BATCH_SIZE: usize = 4;

pub(super) type DecodedPngThumbnail = (PathBuf, Option<DecodedImage>);

/// Bounded LRU path-keyed cache for downsampled clipboard image previews with cancellable loading.
pub(super) struct ThumbnailCache {
    inner: ImageCache<PathBuf>,
    load_gen: u64,
    load_task: Option<Task<()>>,
}

impl Default for ThumbnailCache {
    fn default() -> Self {
        Self {
            inner: ImageCache::new(MAX_CACHED_ENTRIES, MAX_CACHED_BYTES),
            load_gen: 0,
            load_task: None,
        }
    }
}

impl ThumbnailCache {
    /// Returns a GPU-backed thumbnail image for `path` if loaded.
    pub(super) fn get(&mut self, path: &Path) -> Option<CachedImage> {
        self.inner.get(path)
    }

    /// Evicts cached textures that are no longer referenced in the current result list.
    pub(super) fn prune_unused(&mut self, active: &HashSet<PathBuf>, cx: &mut App) {
        self.inner.prune_unused(active, cx);
    }

    /// Cancels in-flight loading tasks and drops all cached thumbnail VRAM immediately.
    pub(super) fn clear(&mut self, window: Option<&mut Window>, cx: &mut App) {
        self.load_gen = self.load_gen.wrapping_add(1);
        self.load_task = None;
        self.inner.clear(window, cx);
    }

    /// Queues streaming background reads for the top visible image clipboard items (capped at
    /// `MAX_CACHED_ENTRIES` to prevent bottom items from evicting top visible cards).
    pub(super) fn ensure_loaded(
        &mut self,
        items: &[ClipboardItem],
        cx: &mut Context<ClipboardTabView>,
    ) {
        let mut seen = HashSet::new();
        let mut to_load = Vec::new();
        let limit = self.inner.max_entries();

        for path in items
            .iter()
            .filter(|item| item.kind == ContentKind::Image)
            .filter_map(|item| item.image_path.as_ref())
            .take(limit)
        {
            if !self.inner.contains(path) && seen.insert(path.clone()) {
                to_load.push(path.clone());
            }
        }

        if to_load.is_empty() {
            return;
        }
        for path in &to_load {
            self.inner.mark_loading(path.clone());
        }

        self.load_gen = self.load_gen.wrapping_add(1);
        let wave = self.load_gen;
        self.load_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            for chunk in to_load.chunks(BATCH_SIZE) {
                let batch = chunk.to_vec();
                let loaded: Vec<DecodedPngThumbnail> = cx
                    .background_executor()
                    .spawn(async move {
                        batch
                            .into_iter()
                            .map(|path| {
                                let decoded = read_decoded_png(&path);
                                (path, decoded)
                            })
                            .collect()
                    })
                    .await;

                let keep_going = this.update(cx, |view, cx| {
                    view.apply_loaded_thumbnails(wave, loaded, cx)
                });
                if !matches!(keep_going, Ok(true)) {
                    break;
                }
            }
        }));
    }

    /// Commits loaded thumbnails into GPUI textures if `gen` still matches the active load wave.
    pub(super) fn apply_loaded(
        &mut self,
        wave: u64,
        loaded: Vec<DecodedPngThumbnail>,
        cx: &mut App,
    ) -> bool {
        if self.load_gen != wave {
            return false;
        }
        for (path, result) in loaded {
            self.inner.commit(path, result, cx);
        }
        true
    }
}

fn read_decoded_png(path: &Path) -> Option<DecodedImage> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > MAX_CLIPBOARD_THUMBNAIL_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let format = detect_image_format(&bytes)?;
    if format != ImageFormat::Png {
        return None;
    }
    decode_to_render_image(format, &bytes, CLIPBOARD_THUMB_MAX_SIDE_PX)
}
