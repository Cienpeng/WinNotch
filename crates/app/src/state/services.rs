use blackhole::BlackholeService;
use clipboard::ClipboardService;
use core_state::StateEvent;
use gpui_kit::AnyWindowHandle;
use launcher::LauncherService;
use lyrics::LyricController;
use media_smtc::SmtcController;
use plugins_db::PluginsDb;
use sticker_board::StickerBoardService;
use sticky_note::StickyNoteService;
use win_platform::{ClipboardWatcherGuard, EverythingClient, PinWindowGuard, PinWindowHandle};

use super::AppRuntime;

impl AppRuntime {
    /// Returns a cloned SMTC controller handle if initialized.
    pub(crate) fn media_controller(&self) -> Option<SmtcController> {
        self.media_controller.clone()
    }

    /// Returns a cloned lyric controller handle if initialized.
    pub(crate) fn lyric_controller(&self) -> Option<LyricController> {
        self.lyric_controller.clone()
    }

    /// Returns a cloned blackhole index service if initialized.
    pub(crate) fn blackhole_service(&self) -> Option<BlackholeService> {
        self.blackhole_service.clone()
    }

    /// Returns a cloned semantic clipboard service if initialized.
    pub(crate) fn clipboard_service(&self) -> Option<ClipboardService> {
        self.clipboard_service.clone()
    }

    /// Returns a cloned shared `PluginsDb` handle if initialized.
    pub(crate) fn plugins_db(&self) -> Option<PluginsDb> {
        self.plugins_db.clone()
    }

    /// Stores a lazily opened shared `PluginsDb` handle.
    pub(crate) fn set_plugins_db(&mut self, db: PluginsDb) {
        self.plugins_db = Some(db);
    }

    /// Returns a cloned sticky-note service handle if initialized.
    pub(crate) fn sticky_note_service(&self) -> Option<StickyNoteService> {
        self.sticky_note_service.clone()
    }

    /// Stores a lazily initialized sticky-note service handle.
    pub(crate) fn set_sticky_note_service(&mut self, service: StickyNoteService) {
        self.sticky_note_service = Some(service);
    }

    /// Returns a cloned sticker-board service handle if initialized.
    pub(crate) fn sticker_board_service(&self) -> Option<StickerBoardService> {
        self.sticker_board_service.clone()
    }

    /// Stores a lazily initialized sticker-board service handle.
    pub(crate) fn set_sticker_board_service(&mut self, service: StickerBoardService) {
        self.sticker_board_service = Some(service);
    }

    /// Returns a cloned launcher service if initialized.
    pub(crate) fn launcher_service(&self) -> Option<LauncherService> {
        self.launcher_service.clone()
    }

    /// Returns an existing launcher service or lazily creates one on demand.
    pub(crate) fn get_or_init_launcher_service(&mut self) -> LauncherService {
        self.launcher_service
            .get_or_insert_with(LauncherService::new)
            .clone()
    }

    /// Stores a lazily initialized launcher service.
    pub(crate) fn set_launcher_service(&mut self, service: LauncherService) {
        self.launcher_service = Some(service);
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

    /// Marks `id` as currently opening (returns `false` if already open or in flight).
    pub(crate) fn begin_opening_sticker(&mut self, id: &str) -> bool {
        if self.sticker_windows.contains_key(id) || self.opening_stickers.contains(id) {
            return false;
        }
        self.opening_stickers.insert(id.to_owned());
        true
    }

    /// Clears the in-flight opening marker for `id`.
    pub(crate) fn finish_opening_sticker(&mut self, id: &str) {
        self.opening_stickers.remove(id);
    }

    /// Records a newly opened floating sticker window handle.
    pub(crate) fn insert_sticker_window(&mut self, id: String, handle: AnyWindowHandle) {
        self.opening_stickers.remove(&id);
        self.sticker_windows.insert(id, handle);
    }

    /// Removes and returns the floating sticker window handle for `id`, if open.
    pub(crate) fn take_sticker_window(&mut self, id: &str) -> Option<AnyWindowHandle> {
        self.opening_stickers.remove(id);
        self.sticker_windows.remove(id)
    }

    /// Drains and returns all tracked floating sticker window handles.
    pub(crate) fn take_all_sticker_windows(&mut self) -> Vec<AnyWindowHandle> {
        self.opening_stickers.clear();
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

    /// Removes and returns SMTC and lyric controllers for off-thread shutdown/teardown.
    pub(crate) fn take_media_services(
        &mut self,
    ) -> (Option<SmtcController>, Option<LyricController>) {
        self.last_lyric_request = None;
        self.live_media = media_smtc::MediaSessionState::NoSession;
        (self.media_controller.take(), self.lyric_controller.take())
    }

    /// Stores a lazily opened blackhole service and broadcasts its initial item count.
    pub(crate) fn set_blackhole_service(&mut self, service: BlackholeService, count: usize) {
        self.blackhole_service = Some(service);
        if self.state.set_blackhole_count(count) {
            self.event_bus
                .publish_event(StateEvent::BlackholeCountChanged(count));
        }
    }

    /// Removes and returns the blackhole service so its SQLite connection can close.
    pub(crate) fn take_blackhole_service(&mut self) -> Option<BlackholeService> {
        self.blackhole_service.take()
    }

    /// Stores a lazily opened semantic clipboard service.
    pub(crate) fn set_clipboard_service(&mut self, service: ClipboardService) {
        self.clipboard_service = Some(service);
    }

    /// Returns `true` when the Win32 clipboard watcher guard is active.
    pub(crate) fn has_clipboard_watcher(&self) -> bool {
        self.clipboard_watcher_guard.is_some()
    }

    /// Stores a lazily started Win32 clipboard watcher guard.
    pub(crate) fn set_clipboard_watcher_guard(&mut self, guard: ClipboardWatcherGuard) {
        self.clipboard_watcher_guard = Some(guard);
    }

    /// Removes clipboard service and Win32 watcher guard for off-thread shutdown.
    pub(crate) fn take_clipboard_services(
        &mut self,
    ) -> (Option<ClipboardService>, Option<ClipboardWatcherGuard>) {
        (
            self.clipboard_service.take(),
            self.clipboard_watcher_guard.take(),
        )
    }

    /// Removes the sticky-note service, also releasing `PluginsDb` if sticker board is disabled.
    pub(crate) fn take_sticky_note_service(
        &mut self,
    ) -> (Option<StickyNoteService>, Option<PluginsDb>) {
        let svc = self.sticky_note_service.take();
        let db = if self.sticker_board_service.is_none() {
            self.plugins_db.take()
        } else {
            None
        };
        (svc, db)
    }

    /// Removes the sticker-board service, also releasing `PluginsDb` if sticky notes are disabled.
    pub(crate) fn take_sticker_board_service(
        &mut self,
    ) -> (Option<StickerBoardService>, Option<PluginsDb>) {
        let svc = self.sticker_board_service.take();
        let db = if self.sticky_note_service.is_none() {
            self.plugins_db.take()
        } else {
            None
        };
        (svc, db)
    }

    /// Stores a lazily started Everything IPC client.
    pub(crate) fn set_everything_client(&mut self, client: EverythingClient) {
        self.everything_client = Some(client);
    }

    /// Removes launcher service and Everything IPC worker for off-thread shutdown.
    pub(crate) fn take_launcher_services(
        &mut self,
    ) -> (Option<LauncherService>, Option<EverythingClient>) {
        self.launcher_apps_indexed = false;
        (self.launcher_service.take(), self.everything_client.take())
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

    /// Returns `true` when the pin-window tracker service is active.
    pub(crate) fn has_pin_window_service(&self) -> bool {
        self.pin_window_guard.is_some()
    }

    /// Installs a lazily started pin-window tracker service.
    pub(crate) fn set_pin_window_service(
        &mut self,
        guard: PinWindowGuard,
        handle: PinWindowHandle,
    ) {
        self.pin_window_guard = Some(guard);
        self.pin_window_handle = Some(handle);
    }

    /// Removes pin-window handle and tracker guard for off-thread unpin + shutdown.
    pub(crate) fn take_pin_window_service(
        &mut self,
    ) -> (Option<PinWindowHandle>, Option<PinWindowGuard>) {
        (self.pin_window_handle.take(), self.pin_window_guard.take())
    }
}
