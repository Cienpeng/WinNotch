use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use gpui_kit::{App, AsyncApp, Context, Image, ImageFormat};
use sticker_board::{StickerItem, StickerSource};

use crate::ui::image_cache::{detect_image_format, downsample_if_needed};

use super::StickerBoardTabView;

const THUMB_MAX_SIDE_PX: u32 = 320;
const MAX_THUMB_FILE_BYTES: u64 = 24 * 1024 * 1024;
const MAX_CACHED_ENTRIES: usize = 48;
const MAX_CACHED_BYTES: usize = 24 * 1024 * 1024;
const BATCH_SIZE: usize = 4;

pub(super) type LoadedStickerThumb = (String, Option<(ImageFormat, Vec<u8>)>);

enum ThumbEntry {
    Loading,
    Ready { image: Arc<Image>, est_bytes: usize },
    Failed,
}

/// Bounded LRU ID-keyed texture cache for sidebar sticker previews.
#[derive(Default)]
pub(super) struct StickerThumbCache {
    entries: HashMap<String, ThumbEntry>,
    lru_order: VecDeque<String>,
    current_est_bytes: usize,
}

impl StickerThumbCache {
    pub(super) fn get(&mut self, id: &str) -> Option<Arc<Image>> {
        match self.entries.get(id) {
            Some(ThumbEntry::Ready { image, .. }) => {
                let image = image.clone();
                self.touch_lru(id);
                Some(image)
            }
            _ => None,
        }
    }

    pub(super) fn prune_unused(&mut self, active_ids: &HashSet<String>, cx: &mut App) {
        let stale: Vec<String> = self
            .entries
            .keys()
            .filter(|id| !active_ids.contains(*id))
            .cloned()
            .collect();
        for id in stale {
            self.remove_entry(&id, cx);
        }
        self.lru_order.retain(|id| self.entries.contains_key(id));
    }

    pub(super) fn clear(&mut self, cx: &mut App) {
        for (_, entry) in self.entries.drain() {
            if let ThumbEntry::Ready { image, .. } = entry {
                image.remove_asset(cx);
            }
        }
        self.lru_order.clear();
        self.current_est_bytes = 0;
    }

    pub(super) fn ensure_loaded(
        &mut self,
        items: &[StickerItem],
        cx: &mut Context<StickerBoardTabView>,
    ) {
        let pending: Vec<(String, StickerSource)> = items
            .iter()
            .filter(|item| !self.entries.contains_key(&item.id))
            .map(|item| (item.id.clone(), item.source.clone()))
            .collect();
        if pending.is_empty() {
            return;
        }
        for (id, _) in &pending {
            self.entries.insert(id.clone(), ThumbEntry::Loading);
            self.touch_lru(id);
        }

        cx.spawn(async move |this, cx: &mut AsyncApp| {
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

                if this
                    .update(cx, |view, cx| {
                        view.apply_loaded_thumbnails(loaded, cx);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn apply_loaded(&mut self, loaded: Vec<LoadedStickerThumb>, cx: &mut App) {
        for (id, payload) in loaded {
            if !matches!(self.entries.get(&id), Some(ThumbEntry::Loading)) {
                continue;
            }
            match payload {
                Some((format, bytes)) if !bytes.is_empty() => {
                    let est_bytes = (THUMB_MAX_SIDE_PX as usize)
                        .saturating_mul(THUMB_MAX_SIDE_PX as usize)
                        .saturating_mul(4)
                        .max(bytes.len());
                    let image = Arc::new(Image::from_bytes(format, bytes));
                    self.entries
                        .insert(id.clone(), ThumbEntry::Ready { image, est_bytes });
                    self.current_est_bytes = self.current_est_bytes.saturating_add(est_bytes);
                    self.touch_lru(&id);
                    self.evict_over_budget(cx);
                }
                _ => {
                    self.entries.insert(id.clone(), ThumbEntry::Failed);
                    self.touch_lru(&id);
                    self.evict_over_budget(cx);
                }
            }
        }
    }

    fn touch_lru(&mut self, id: &str) {
        if self.lru_order.back().map(String::as_str) == Some(id) {
            return;
        }
        self.lru_order.retain(|existing| existing.as_str() != id);
        self.lru_order.push_back(id.to_owned());
    }

    fn remove_entry(&mut self, id: &str, cx: &mut App) {
        if let Some(ThumbEntry::Ready { image, est_bytes }) = self.entries.remove(id) {
            self.current_est_bytes = self.current_est_bytes.saturating_sub(est_bytes);
            image.remove_asset(cx);
        }
    }

    fn evict_over_budget(&mut self, cx: &mut App) {
        let mut skipped_loading = 0usize;
        while self.entries.len() > MAX_CACHED_ENTRIES || self.current_est_bytes > MAX_CACHED_BYTES {
            let Some(oldest) = self.lru_order.pop_front() else {
                break;
            };
            if matches!(self.entries.get(&oldest), Some(ThumbEntry::Loading)) {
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

fn decode_thumbnail(source: StickerSource) -> Option<(ImageFormat, Vec<u8>)> {
    match source {
        StickerSource::FilePath(path) => {
            let meta = std::fs::metadata(&path).ok()?;
            if meta.len() == 0 || meta.len() > MAX_THUMB_FILE_BYTES {
                return None;
            }
            let bytes = std::fs::read(&path).ok()?;
            let format = detect_image_format(&bytes)?;
            let (fmt, compact) = downsample_if_needed(format, bytes, THUMB_MAX_SIDE_PX);
            (!compact.is_empty()).then_some((fmt, compact))
        }
        StickerSource::MemoryPng(bytes) => {
            let (fmt, compact) =
                downsample_if_needed(ImageFormat::Png, bytes.as_ref().clone(), THUMB_MAX_SIDE_PX);
            (!compact.is_empty()).then_some((fmt, compact))
        }
    }
}
