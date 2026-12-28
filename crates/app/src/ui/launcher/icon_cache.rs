use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use gpui_kit::{App, AsyncApp, Context, ImageFormat, Task, Window};
use launcher::{ResultKind, SearchResult};

use crate::ui::image_cache::{CachedImage, DecodedImage, ImageCache, decode_to_render_image};

use super::LauncherView;

const EXTRACTED_ICON_SIZE_PX: u32 = 48;
const MAX_CACHED_ICONS: usize = 96;
const MAX_CACHED_ICON_BYTES: usize = 4 * 1024 * 1024;
const MAX_CACHED_PNG_BYTES: usize = 1024 * 1024;
const BATCH_SIZE: usize = 6;

type LoadedIcon = (PathBuf, Option<(Vec<u8>, Option<DecodedImage>)>);

struct PngCacheEntry {
    bytes: Vec<u8>,
    last_used: u64,
}

/// Asynchronous bounded LRU in-memory app icon cache backed by `win_platform::extract_app_icon_png`.
///
/// GPU textures are freed immediately via `drop_image` when the launcher hides while compact PNG
/// bytes stay in RAM to avoid re-running Win32 COM/Shell icon extraction on subsequent opens.
/// In-flight background extraction tasks are cancelled cleanly on hide or re-query.
pub(super) struct AppIconCache {
    inner: ImageCache<PathBuf>,
    png_bytes: HashMap<PathBuf, PngCacheEntry>,
    png_tick: u64,
    png_total_bytes: usize,
    load_gen: u64,
    load_task: Option<Task<()>>,
}

impl AppIconCache {
    /// Creates an empty in-memory icon cache.
    pub(super) fn new() -> Self {
        Self {
            inner: ImageCache::new(MAX_CACHED_ICONS, MAX_CACHED_ICON_BYTES),
            png_bytes: HashMap::new(),
            png_tick: 0,
            png_total_bytes: 0,
            load_gen: 0,
            load_task: None,
        }
    }

    /// Returns a loaded GPU-backed PNG image for `path`, if ready.
    pub(super) fn get(&mut self, path: &Path) -> Option<CachedImage> {
        self.inner.get(path)
    }

    /// Cancels in-flight icon extraction and drops cached GPU VRAM while keeping PNG bytes in RAM.
    pub(super) fn clear(&mut self, window: Option<&mut Window>, cx: &mut App) {
        self.load_gen = self.load_gen.wrapping_add(1);
        self.load_task = None;
        self.inner.clear(window, cx);
    }

    /// Queues streaming background extraction for uncached `ResultKind::App` paths (capped at
    /// `MAX_CACHED_ICONS`), immediately decoding any entries already cached in RAM.
    pub(super) fn ensure_loaded(
        &mut self,
        results: &[SearchResult],
        cx: &mut Context<LauncherView>,
    ) {
        let mut seen = HashSet::new();
        let mut to_extract = Vec::new();
        let mut to_restore = Vec::new();
        let limit = self.inner.max_entries();

        for path in results
            .iter()
            .filter(|item| item.kind == ResultKind::App)
            .filter_map(|item| item.path.as_ref())
            .take(limit)
        {
            if self.inner.contains(path) || !seen.insert(path.clone()) {
                continue;
            }
            if let Some(entry) = self.png_bytes.get_mut(path) {
                self.png_tick = self.png_tick.wrapping_add(1);
                entry.last_used = self.png_tick;
                to_restore.push((path.clone(), entry.bytes.clone()));
            } else {
                to_extract.push(path.clone());
            }
        }

        for (path, bytes) in to_restore {
            self.inner.mark_loading(path.clone());
            let decoded = decode_to_render_image(ImageFormat::Png, &bytes, EXTRACTED_ICON_SIZE_PX);
            self.inner.commit(path, decoded, cx);
        }

        if to_extract.is_empty() {
            return;
        }
        for path in &to_extract {
            self.inner.mark_loading(path.clone());
        }

        self.load_gen = self.load_gen.wrapping_add(1);
        let wave = self.load_gen;
        self.load_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            for chunk in to_extract.chunks(BATCH_SIZE) {
                let batch = chunk.to_vec();
                let loaded: Vec<LoadedIcon> = cx
                    .background_executor()
                    .spawn(async move {
                        batch
                            .into_iter()
                            .map(|path| {
                                let extracted = win_platform::extract_app_icon_png(
                                    &path,
                                    EXTRACTED_ICON_SIZE_PX,
                                )
                                .ok()
                                .map(|png| {
                                    let decoded = decode_to_render_image(
                                        ImageFormat::Png,
                                        &png,
                                        EXTRACTED_ICON_SIZE_PX,
                                    );
                                    (png, decoded)
                                });
                                (path, extracted)
                            })
                            .collect()
                    })
                    .await;

                let keep_going = this.update(cx, |view, cx| {
                    if view.icon_cache.apply_loaded(wave, loaded, cx) {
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

    fn apply_loaded(&mut self, wave: u64, loaded: Vec<LoadedIcon>, cx: &mut App) -> bool {
        if self.load_gen != wave {
            return false;
        }
        for (path, extracted) in loaded {
            match extracted {
                Some((bytes, decoded)) => {
                    if !bytes.is_empty() {
                        self.store_png_bytes(path.clone(), bytes);
                    }
                    self.inner.commit(path, decoded, cx);
                }
                None => {
                    self.inner.commit(path, None, cx);
                }
            }
        }
        true
    }

    fn store_png_bytes(&mut self, path: PathBuf, bytes: Vec<u8>) {
        if bytes.len() > MAX_CACHED_PNG_BYTES {
            return;
        }
        self.png_tick = self.png_tick.wrapping_add(1);
        let tick = self.png_tick;
        let new_len = bytes.len();
        if let Some(old) = self.png_bytes.insert(
            path,
            PngCacheEntry {
                bytes,
                last_used: tick,
            },
        ) {
            self.png_total_bytes = self.png_total_bytes.saturating_sub(old.bytes.len());
        }
        self.png_total_bytes = self.png_total_bytes.saturating_add(new_len);

        while self.png_bytes.len() > MAX_CACHED_ICONS || self.png_total_bytes > MAX_CACHED_PNG_BYTES
        {
            let oldest = self
                .png_bytes
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(k, _)| k.clone());
            let Some(victim) = oldest else {
                break;
            };
            if let Some(removed) = self.png_bytes.remove(&victim) {
                self.png_total_bytes = self.png_total_bytes.saturating_sub(removed.bytes.len());
            }
        }
    }
}
