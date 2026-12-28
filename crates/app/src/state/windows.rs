use std::time::Instant;

use core_state::SidebarTab;
use gpui_kit::{AnyWindowHandle, Entity, Task};
use win_platform::PlatformWindowHandle;

use crate::ui::clipboard_detail_window::ClipboardDetailWindow;
use crate::ui::launcher::LauncherView;
use crate::ui::settings::SettingsWindow;
use crate::ui::sidebar::SidebarView;
use crate::ui::tray_menu::TrayMenuView;

use super::AppRuntime;

/// Reusable lifecycle slot for a single-instance GPUI window, its view entity,
/// Win32 HWND, and optional delayed idle-teardown timer.
pub(crate) struct WindowSlot<V, H = AnyWindowHandle, E = Entity<V>> {
    handle: Option<H>,
    view: Option<E>,
    platform: Option<PlatformWindowHandle>,
    teardown_task: Option<Task<()>>,
    teardown_gen: u64,
    _marker: std::marker::PhantomData<fn() -> V>,
}

impl<V, H, E> Default for WindowSlot<V, H, E> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V, H, E> WindowSlot<V, H, E> {
    /// Creates an empty slot with no backing window or pending teardown task.
    pub(crate) const fn new() -> Self {
        Self {
            handle: None,
            view: None,
            platform: None,
            teardown_task: None,
            teardown_gen: 0,
            _marker: std::marker::PhantomData,
        }
    }

    /// Stores an opened GPUI window and its root view entity, cancelling any pending teardown.
    pub(crate) fn set(&mut self, handle: H, view: E) {
        self.cancel_teardown();
        self.handle = Some(handle);
        self.view = Some(view);
    }

    /// Records the native Win32 HWND associated with this window slot.
    pub(crate) fn set_platform(&mut self, handle: PlatformWindowHandle) {
        self.platform = Some(handle);
    }

    /// Returns the native Win32 HWND, if registered.
    pub(crate) const fn platform(&self) -> Option<PlatformWindowHandle> {
        self.platform
    }

    /// Returns the tracked GPUI window handle and root view entity, if open.
    pub(crate) fn get(&self) -> Option<(H, E)>
    where
        H: Copy,
        E: Clone,
    {
        Some((self.handle?, self.view.clone()?))
    }

    /// Returns `true` when this slot currently holds a GPUI window handle.
    pub(crate) const fn has_window(&self) -> bool {
        self.handle.is_some()
    }

    /// Clears the slot (cancelling any pending teardown timer) and returns its window handle.
    pub(crate) fn take(&mut self) -> Option<H> {
        self.cancel_teardown();
        self.platform = None;
        self.view = None;
        self.handle.take()
    }

    /// Cancels any scheduled idle teardown timer and advances the teardown generation.
    pub(crate) fn cancel_teardown(&mut self) {
        self.teardown_gen = self.teardown_gen.wrapping_add(1);
        self.teardown_task = None;
    }

    /// Starts a new idle teardown generation if a window is currently stored.
    pub(crate) fn begin_teardown(&mut self) -> Option<u64> {
        self.handle.as_ref()?;
        self.teardown_gen = self.teardown_gen.wrapping_add(1);
        self.teardown_task = None;
        Some(self.teardown_gen)
    }

    /// Stores the active teardown timer task if `generation` is still current.
    pub(crate) fn set_teardown_task(&mut self, generation: u64, task: Task<()>) {
        if self.teardown_gen == generation && self.handle.is_some() {
            self.teardown_task = Some(task);
        }
    }

    /// Takes the window handle for teardown only if `generation` has not been superseded.
    pub(crate) fn take_if_teardown_gen(&mut self, generation: u64) -> Option<H> {
        if self.teardown_gen != generation {
            return None;
        }
        self.take()
    }
}

impl AppRuntime {
    pub(crate) fn settings_slot(&self) -> &WindowSlot<SettingsWindow> {
        &self.settings_slot
    }

    pub(crate) fn settings_slot_mut(&mut self) -> &mut WindowSlot<SettingsWindow> {
        &mut self.settings_slot
    }

    pub(crate) fn settings_platform_handle(&self) -> Option<PlatformWindowHandle> {
        self.settings_slot.platform()
    }

    pub(crate) fn settings_window(&self) -> Option<(AnyWindowHandle, Entity<SettingsWindow>)> {
        self.settings_slot.get()
    }

    pub(crate) fn take_settings_window(&mut self) -> Option<AnyWindowHandle> {
        self.resume_hotkeys();
        self.settings_slot.take()
    }

    pub(crate) fn clipboard_detail_slot(&self) -> &WindowSlot<ClipboardDetailWindow> {
        &self.clipboard_detail_slot
    }

    pub(crate) fn clipboard_detail_slot_mut(&mut self) -> &mut WindowSlot<ClipboardDetailWindow> {
        &mut self.clipboard_detail_slot
    }

    pub(crate) fn clipboard_detail_platform_handle(&self) -> Option<PlatformWindowHandle> {
        self.clipboard_detail_slot.platform()
    }

    pub(crate) fn take_clipboard_detail_window(&mut self) -> Option<AnyWindowHandle> {
        self.clipboard_detail_slot.take()
    }

    pub(crate) fn tray_menu_slot(&self) -> &WindowSlot<TrayMenuView> {
        &self.tray_menu_slot
    }

    pub(crate) fn tray_menu_slot_mut(&mut self) -> &mut WindowSlot<TrayMenuView> {
        &mut self.tray_menu_slot
    }

    pub(crate) fn is_tray_menu_open(&self) -> bool {
        self.tray_menu_open
    }

    pub(crate) fn tray_menu_last_hidden(&self) -> Option<Instant> {
        self.tray_menu_last_hidden
    }

    pub(crate) fn set_tray_menu_open(&mut self, open: bool, hidden_at: Option<Instant>) {
        self.tray_menu_open = open;
        if let Some(ts) = hidden_at {
            self.tray_menu_last_hidden = Some(ts);
        }
    }

    pub(crate) fn launcher_slot(&self) -> &WindowSlot<LauncherView> {
        &self.launcher_slot
    }

    pub(crate) fn launcher_slot_mut(&mut self) -> &mut WindowSlot<LauncherView> {
        &mut self.launcher_slot
    }

    pub(crate) fn set_notch_window(&mut self, handle: AnyWindowHandle) {
        self.notch_window = Some(handle);
    }

    pub(crate) fn set_notch_platform_handle(&mut self, handle: PlatformWindowHandle) {
        self.notch_platform_handle = Some(handle);
    }

    pub(crate) fn notch_platform_handle(&self) -> Option<PlatformWindowHandle> {
        self.notch_platform_handle
    }

    pub(crate) fn sidebar_slot(&self) -> &WindowSlot<SidebarView> {
        &self.sidebar_slot
    }

    pub(crate) fn sidebar_slot_mut(&mut self) -> &mut WindowSlot<SidebarView> {
        &mut self.sidebar_slot
    }

    pub(crate) fn sidebar_platform_handle(&self) -> Option<PlatformWindowHandle> {
        self.sidebar_slot.platform()
    }

    pub(crate) fn sidebar_window(&self) -> Option<(AnyWindowHandle, Entity<SidebarView>)> {
        self.sidebar_slot.get()
    }

    pub(crate) fn last_sidebar_tab(&self) -> Option<SidebarTab> {
        self.last_sidebar_tab
    }

    pub(crate) fn set_last_sidebar_tab(&mut self, tab: SidebarTab) {
        self.last_sidebar_tab = Some(tab);
    }
}

#[cfg(test)]
#[path = "../../../../tests/app/state/window_slot_tests.rs"]
mod tests;
