use blackhole::BlackholeService;
use clipboard::ClipboardService;
use core_state::StateEvent;
use gpui_kit::AnyWindowHandle;
use lyrics::LyricController;
use media_smtc::SmtcController;
use sticker_board::StickerBoardService;
use sticky_note::StickyNoteService;
use win_platform::{ClipboardWatcherGuard, EverythingClient, PinWindowHandle};

use super::AppRuntime;

impl AppRuntime {
    /// Returns a cloned SMTC controller handle if initialization succeeded.
    pub(crate) fn media_controller(&self) -> Option<SmtcController> {
        self.media_controller.clone()
    }

    /// Returns a cloned lyric controller handle if initialization succeeded.
    pub(crate) fn lyric_controller(&self) -> Option<LyricController> {
        self.lyric_controller.clone()
    }

    /// Returns a cloned blackhole index service if initialization succeeded.
    pub(crate) fn blackhole_service(&self) -> Option<BlackholeService> {
        self.blackhole_service.clone()
    }

    /// Returns a cloned semantic clipboard service if initialization succeeded.
    pub(crate) fn clipboard_service(&self) -> Option<ClipboardService> {
        self.clipboard_service.clone()
    }

    /// Returns a cloned sticky-note service handle if initialization succeeded.
    pub(crate) fn sticky_note_service(&self) -> Option<StickyNoteService> {
        self.sticky_note_service.clone()
    }

    /// Returns a cloned sticker-board service handle if initialization succeeded.
    pub(crate) fn sticker_board_service(&self) -> Option<StickerBoardService> {
        self.sticker_board_service.clone()
    }

    /// Returns `true` when a floating window is currently tracked for `id`.
    pub(crate) fn is_sticker_open(&self, id: &str) -> bool {
        self.sticker_windows.contains_key(id)
    }

    /// Returns the tracked floating window handle for `id`, if currently open.
    pub(crate) fn sticker_window(&self, id: &str) -> Option<AnyWindowHandle> {
        self.sticker_windows.get(id).copied()
    }

    /// Returns the number of currently open floating sticker windows.
    pub(crate) fn open_sticker_count(&self) -> usize {
        self.sticker_windows.len()
    }

    /// Records a newly opened floating sticker window handle.
    pub(crate) fn insert_sticker_window(&mut self, id: String, handle: AnyWindowHandle) {
        self.sticker_windows.insert(id, handle);
    }

    /// Removes and returns the floating sticker window handle for `id`, if open.
    pub(crate) fn take_sticker_window(&mut self, id: &str) -> Option<AnyWindowHandle> {
        self.sticker_windows.remove(id)
    }

    /// Drains and returns all tracked floating sticker window handles.
    pub(crate) fn take_all_sticker_windows(&mut self) -> Vec<AnyWindowHandle> {
        self.sticker_windows.drain().map(|(_, h)| h).collect()
    }

    /// Returns a cloned Everything IPC client if initialized.
    pub(crate) fn everything_client(&self) -> Option<EverythingClient> {
        self.everything_client.clone()
    }

    /// Stores a lazily started SMTC media controller.
    pub(crate) fn set_media_controller(&mut self, ctrl: SmtcController) {
        self.media_controller = Some(ctrl);
    }

    /// Stores a lazily started lyric worker controller.
    pub(crate) fn set_lyric_controller(&mut self, ctrl: LyricController) {
        self.lyric_controller = Some(ctrl);
    }

    /// Stores a lazily opened blackhole service and broadcasts its initial item count.
    pub(crate) fn set_blackhole_service(&mut self, service: BlackholeService, count: usize) {
        self.blackhole_service = Some(service);
        if self.state.set_blackhole_count(count) {
            self.event_bus
                .publish_event(StateEvent::BlackholeCountChanged(count));
        }
    }

    /// Stores a lazily opened semantic clipboard service.
    pub(crate) fn set_clipboard_service(&mut self, service: ClipboardService) {
        self.clipboard_service = Some(service);
    }

    /// Returns `true` when the Win32 clipboard watcher guard is active.
    pub(crate) fn has_clipboard_watcher(&self) -> bool {
        self._clipboard_watcher_guard.is_some()
    }

    /// Stores a lazily started Win32 clipboard watcher guard.
    pub(crate) fn set_clipboard_watcher_guard(&mut self, guard: ClipboardWatcherGuard) {
        self._clipboard_watcher_guard = Some(guard);
    }

    /// Stores a lazily started Everything IPC client.
    pub(crate) fn set_everything_client(&mut self, client: EverythingClient) {
        self.everything_client = Some(client);
    }

    /// Marks Start Menu app indexing as started; returns `true` only on the first transition.
    pub(crate) fn mark_launcher_apps_indexing(&mut self) -> bool {
        let was_indexed = self.launcher_apps_indexed;
        self.launcher_apps_indexed = true;
        !was_indexed
    }

    /// Returns a cloned pin-window tracker handle if initialized.
    pub(crate) fn pin_window_handle(&self) -> Option<PinWindowHandle> {
        self.pin_window_handle.clone()
    }

    /// Lazily starts the pin-window service when toggled on after starting with `pin_window = false`.
    pub(crate) fn ensure_pin_window_service(&mut self) {
        if self.pin_window_guard.is_some() {
            return;
        }
        match win_platform::start_pin_window_service(pin_window::BorderStyle::default()) {
            Ok((guard, handle)) => {
                self.pin_window_guard = Some(guard);
                self.pin_window_handle = Some(handle);
            }
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "failed to start pin-window tracker on runtime toggle-on"
                );
            }
        }
    }
}
