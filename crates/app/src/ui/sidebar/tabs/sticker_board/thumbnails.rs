use std::collections::HashSet;

use gpui_kit::{App, AsyncApp, Context, ImageFormat, Task, Window};
use sticker_board::{StickerItem, StickerSource};

use crate::ui::image_cache::{
    CachedImage, DecodedImage, ImageCache, decode_to_render_image, detect_image_format,
};

use super::StickerBoardTabView;

const THUMB_MAX_SIDE_PX: u32 = 320;
const MAX_THUMB_FILE_BYTES: u64 = 24 * 1024 * 1024;
const MAX_CACHED_ENTRIES: usize = 48;
const MAX_CACHED_BYTES: usize = 24 * 1024 * 1024;
const BATCH_SIZE: usize = 4;

pub(super) type LoadedStickerThumb = (String, Option<DecodedImage>);

/// Bounded LRU ID-keyed texture cache for sidebar sticker previews with cancellable loading.
pub(super) struct StickerThumbCache {
    inner: ImageCache<String>,
    load_gen: u64,
    load_task: Option<Task<()>>,
}

impl Default for StickerThumbCache {
    fn default() -> Self {
        Self {
            inner: ImageCache::new(MAX_CACHED_ENTRIES, MAX_CACHED_BYTES),
            load_gen: 0,
            load_task: None,
        }
    }
}

impl StickerThumbCache {
    pub(super) fn get(&mut self, id: &str) -> Option<CachedImage> {
        self.inner.get(id)
    }

    pub(super) fn prune_unused(&mut self, active_ids: &HashSet<String>, cx: &mut App) {
        self.inner.prune_unused(active_ids, cx);
    }

    pub(super) fn clear(&mut self, window: Option<&mut Window>, cx: &mut App) {
        self.load_gen = self.load_gen.wrapping_add(1);
        self.load_task = None;
        self.inner.clear(window, cx);
    }

    /// Loads at most the top `MAX_CACHED_ENTRIES` sticker thumbnails so bottom entries never
    /// evict top visible cards from the LRU cache.
    pub(super) fn ensure_loaded(
        &mut self,
        items: &[StickerItem],
        cx: &mut Context<StickerBoardTabView>,
    ) {
        let limit = self.inner.max_entries();
        let pending: Vec<(String, StickerSource)> = items
            .iter()
            .take(limit)
            .filter(|item| !self.inner.contains(&item.id))
            .map(|item| (item.id.clone(), item.source.clone()))
            .collect();
        if pending.is_empty() {
            return;
        }
        for (id, _) in &pending {
            self.inner.mark_loading(id.clone());
        }

        self.load_gen = self.load_gen.wrapping_add(1);
        let wave = self.load_gen;
        self.load_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            for chunk in pending.chunks(BATCH_SIZE) {
                let batch = chunk.to_vec();
                let loaded: Vec<LoadedStickerThumb> = cx
                    .background_executor()
                    .spawn(async move {
                        batch
                            .into_iter()
                            .map(|(id, source)| (id, decode_thumbnail(source)))
                            .collect()
                    })
                    .await;

                let keep_going = this.update(cx, |view, cx| {
                    if view.apply_loaded_thumbnails(wave, loaded, cx) {
                        cx.notify();
                        true
                    } else {
                        false
                    }
                });
                if !matches!(keep_going, Ok(true)) {
                    break;
                }
            }
        }));
    }

    pub(super) fn apply_loaded(
        &mut self,
        wave: u64,
        loaded: Vec<LoadedStickerThumb>,
        cx: &mut App,
    ) -> bool {
        if self.load_gen != wave {
            return false;
        }
        for (id, payload) in loaded {
            self.inner.commit(id, payload, cx);
        }
        true
    }
}

fn decode_thumbnail(source: StickerSource) -> Option<DecodedImage> {
    match source {
        StickerSource::FilePath(path) => {
            let meta = std::fs::metadata(&path).ok()?;
            if meta.len() == 0 || meta.len() > MAX_THUMB_FILE_BYTES {
                return None;
            }
            let bytes = std::fs::read(&path).ok()?;
            let format = detect_image_format(&bytes)?;
            decode_to_render_image(format, &bytes, THUMB_MAX_SIDE_PX)
        }
        StickerSource::MemoryPng(bytes) => {
            // Decode directly from borrowed Arc<Vec<u8>> without cloning the full PNG buffer.
            decode_to_render_image(ImageFormat::Png, bytes.as_slice(), THUMB_MAX_SIDE_PX)
        }
    }
}
