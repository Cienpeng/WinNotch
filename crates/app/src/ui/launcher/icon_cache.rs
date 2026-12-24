use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{App, AsyncApp, Context, Image, ImageFormat};
use launcher::{ResultKind, SearchResult};

use crate::ui::image_cache::ImageCache;

use super::LauncherView;

const EXTRACTED_ICON_SIZE_PX: u32 = 48;
const MAX_CACHED_ICONS: usize = 96;
const MAX_CACHED_ICON_BYTES: usize = 4 * 1024 * 1024;
const MAX_CACHED_PNG_BYTES: usize = 1024 * 1024;
const BATCH_SIZE: usize = 6;

type LoadedIcon = (PathBuf, Option<Vec<u8>>);

/// Asynchronous bounded LRU in-memory app icon cache backed by `win_platform::extract_app_icon_png`.
///
/// GPU textures are freed when the launcher hides while compact PNG bytes stay in RAM to avoid
/// re-running Win32 COM/Shell icon extraction on subsequent opens. Nothing is written to disk.
pub(super) struct AppIconCache {
    inner: ImageCache,
    png_bytes: HashMap<PathBuf, Vec<u8>>,
    png_lru: VecDeque<PathBuf>,
    png_total_bytes: usize,
}

impl AppIconCache {
    /// Creates an empty in-memory icon cache.
    pub(super) fn new() -> Self {
        Self {
            inner: ImageCache::new(MAX_CACHED_ICONS, MAX_CACHED_ICON_BYTES),
            png_bytes: HashMap::new(),
            png_lru: VecDeque::new(),
            png_total_bytes: 0,
        }
    }

    /// Returns a loaded GPU-backed PNG image for `path`, if ready.
    pub(super) fn get(&mut self, path: &Path) -> Option<Arc<Image>> {
        self.inner.get(path)
    }

    /// Drops cached GPU textures when the launcher hides to free VRAM while keeping PNG bytes in RAM.
    pub(super) fn clear(&mut self, cx: &mut App) {
        self.inner.clear(cx);
    }

    /// Queues streaming background extraction for uncached `ResultKind::App` paths, immediately
    /// restoring any entries already cached in RAM.
    pub(super) fn ensure_loaded(
        &mut self,
        results: &[SearchResult],
        cx: &mut Context<LauncherView>,
    ) {
        let mut seen = HashSet::new();
        let mut to_extract = Vec::new();
        let mut to_restore = Vec::new();

        for path in results
            .iter()
            .filter(|item| item.kind == ResultKind::App)
            .filter_map(|item| item.path.as_ref())
        {
            if self.inner.contains(path) || !seen.insert(path.clone()) {
                continue;
            }
            if let Some(bytes) = self.png_bytes.get(path).cloned() {
                self.touch_png_lru(path);
                to_restore.push((path.clone(), bytes));
            } else {
                to_extract.push(path.clone());
            }
        }

        for (path, bytes) in to_restore {
            self.inner.mark_loading(path.clone());
            self.inner.commit(path, Some((ImageFormat::Png, bytes)), cx);
        }

        if to_extract.is_empty() {
            return;
        }
        for path in &to_extract {
            self.inner.mark_loading(path.clone());
        }

        cx.spawn(async move |this, cx: &mut AsyncApp| {
            for chunk in to_extract.chunks(BATCH_SIZE) {
                let batch = chunk.to_vec();
                let loaded: Vec<LoadedIcon> = cx
                    .background_executor()
                    .spawn(async move {
                        batch
                            .into_iter()
                            .map(|path| {
                                let png = win_platform::extract_app_icon_png(
                                    &path,
                                    EXTRACTED_ICON_SIZE_PX,
                                )
                                .ok();
                                (path, png)
                            })
                            .collect()
                    })
                    .await;

                if this
                    .update(cx, |view, cx| {
                        view.icon_cache.apply_loaded(loaded, cx);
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

    fn apply_loaded(&mut self, loaded: Vec<LoadedIcon>, cx: &mut App) {
        for (path, png_opt) in loaded {
            if let Some(ref bytes) = png_opt
                && !bytes.is_empty()
            {
                self.store_png_bytes(path.clone(), bytes.clone());
            }
            self.inner
                .commit(path, png_opt.map(|bytes| (ImageFormat::Png, bytes)), cx);
        }
    }

    fn store_png_bytes(&mut self, path: PathBuf, bytes: Vec<u8>) {
        if bytes.len() > MAX_CACHED_PNG_BYTES {
            return;
        }
        if let Some(old) = self.png_bytes.insert(path.clone(), bytes) {
            self.png_total_bytes = self.png_total_bytes.saturating_sub(old.len());
        }
        if let Some(inserted) = self.png_bytes.get(&path) {
            self.png_total_bytes = self.png_total_bytes.saturating_add(inserted.len());
        }
        self.touch_png_lru(&path);

        while self.png_bytes.len() > MAX_CACHED_ICONS || self.png_total_bytes > MAX_CACHED_PNG_BYTES
        {
            let Some(oldest) = self.png_lru.pop_front() else {
                break;
            };
            if let Some(removed) = self.png_bytes.remove(&oldest) {
                self.png_total_bytes = self.png_total_bytes.saturating_sub(removed.len());
            }
        }
    }

    fn touch_png_lru(&mut self, path: &Path) {
        if self.png_lru.back().map(PathBuf::as_path) == Some(path) {
            return;
        }
        self.png_lru.retain(|p| p.as_path() != path);
        self.png_lru.push_back(path.to_path_buf());
    }
}
