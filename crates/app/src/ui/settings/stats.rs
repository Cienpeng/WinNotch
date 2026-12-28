use std::path::Path;

use core_state::default_data_dir;
use gpui_kit::{AsyncApp, Context};
use lyrics::LyricCache;

use crate::state::AppRuntime;

use super::SettingsWindow;

/// Cached storage usage and Everything connectivity snapshot displayed on the Features page.
#[derive(Debug, Default)]
pub(super) struct CacheStats {
    pub(super) everything_running: Option<bool>,
    pub(super) lyrics_count: Option<usize>,
    pub(super) lyrics_bytes: u64,
    pub(super) blackhole_count: Option<usize>,
    pub(super) blackhole_bytes: u64,
    pub(super) sticky_note_count: Option<usize>,
    pub(super) sticky_note_bytes: u64,
    pub(super) sticker_board_count: Option<usize>,
    pub(super) sticker_board_bytes: u64,
    pub(super) clipboard_count: Option<usize>,
    pub(super) clipboard_bytes: u64,
}

impl SettingsWindow {
    pub(super) fn refresh_stats(&mut self, cx: &mut Context<Self>) {
        let (
            lyric_cache,
            blackhole_service,
            sticky_note_service,
            sticker_board_service,
            clipboard_service,
        ) = {
            let runtime = cx.global::<AppRuntime>();
            (
                runtime.lyric_controller().and_then(|c| c.cache()),
                runtime.blackhole_service(),
                runtime.sticky_note_service(),
                runtime.sticker_board_service(),
                runtime.clipboard_service(),
            )
        };
        self.stats.everything_running = None;
        cx.notify();

        self._stats_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            let computed = cx
                .background_executor()
                .spawn(async move {
                    let everything_running = win_platform::is_everything_running();
                    let data_dir = default_data_dir();
                    let lyrics_count = Some(
                        lyric_cache
                            .and_then(|c| c.count().ok())
                            .or_else(|| LyricCache::count_default_readonly().ok())
                            .unwrap_or(0),
                    );
                    let lyrics_bytes = path_size_bytes(&data_dir.join("lyrics.db"))
                        + path_size_bytes(&data_dir.join("lyrics.db-wal"));
                    let blackhole_count = Some(
                        blackhole_service
                            .and_then(|s| s.count().ok())
                            .or_else(|| blackhole::BlackholeService::count_default_readonly().ok())
                            .unwrap_or(0),
                    );
                    let blackhole_bytes = path_size_bytes(&data_dir.join("blackhole.db"))
                        + path_size_bytes(&data_dir.join("blackhole.db-wal"));
                    let (sticky_note_count, sticky_note_bytes) =
                        match sticky_note_service.and_then(|s| s.usage().ok()) {
                            Some((c, b)) => (Some(c), b),
                            None => (Some(0), 0),
                        };
                    let (sticker_board_count, sticker_board_bytes) =
                        match sticker_board_service.and_then(|s| s.usage().ok()) {
                            Some((c, b)) => (Some(c), b),
                            None => (Some(0), 0),
                        };
                    let clipboard_count = Some(
                        clipboard_service
                            .and_then(|s| s.count().ok())
                            .or_else(|| clipboard::ClipboardService::count_default_readonly().ok())
                            .unwrap_or(0),
                    );
                    let clipboard_bytes = path_size_bytes(&data_dir.join("clipboard.db"))
                        + path_size_bytes(&data_dir.join("clipboard.db-wal"))
                        + path_size_bytes(&data_dir.join("clipboard_images"));
                    CacheStats {
                        everything_running: Some(everything_running),
                        lyrics_count,
                        lyrics_bytes,
                        blackhole_count,
                        blackhole_bytes,
                        sticky_note_count,
                        sticky_note_bytes,
                        sticker_board_count,
                        sticker_board_bytes,
                        clipboard_count,
                        clipboard_bytes,
                    }
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                view.stats = computed;
                cx.notify();
            });
        }));
    }
}

/// Recursively sums regular file sizes under `path` (0 when missing or unreadable).
fn path_size_bytes(path: &Path) -> u64 {
    let Ok(meta) = std::fs::metadata(path) else {
        return 0;
    };
    if meta.is_file() {
        return meta.len();
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| path_size_bytes(&entry.path()))
        .sum()
}
