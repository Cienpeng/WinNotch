use std::time::Instant;

use gpui_kit::{AnyWindowHandle, Entity};
use win_platform::PlatformWindowHandle;

use crate::ui::clipboard_detail_window::ClipboardDetailWindow;
use crate::ui::launcher::LauncherView;
use crate::ui::settings::SettingsWindow;
use crate::ui::sidebar::SidebarView;
use crate::ui::tray_menu::TrayMenuView;

use super::AppRuntime;

impl AppRuntime {
    pub(crate) fn set_settings_window(
        &mut self,
        handle: AnyWindowHandle,
        view: Entity<SettingsWindow>,
    ) {
        self.settings_window = Some(handle);
        self.settings_view = Some(view);
    }

    pub(crate) fn set_settings_platform_handle(&mut self, handle: PlatformWindowHandle) {
        self.settings_platform_handle = Some(handle);
    }

    pub(crate) fn settings_platform_handle(&self) -> Option<PlatformWindowHandle> {
        self.settings_platform_handle
    }

    pub(crate) fn settings_window(&self) -> Option<(AnyWindowHandle, Entity<SettingsWindow>)> {
        Some((self.settings_window?, self.settings_view.clone()?))
    }

    pub(crate) fn take_settings_window(&mut self) -> Option<AnyWindowHandle> {
        self.resume_hotkeys();
        self.settings_platform_handle = None;
        self.settings_view = None;
        self.settings_window.take()
    }

    pub(crate) fn set_clipboard_detail_window(
        &mut self,
        handle: AnyWindowHandle,
        view: Entity<ClipboardDetailWindow>,
    ) {
        self.clipboard_detail_window = Some(handle);
        self.clipboard_detail_view = Some(view);
    }

    pub(crate) fn set_clipboard_detail_platform_handle(&mut self, handle: PlatformWindowHandle) {
        self.clipboard_detail_platform_handle = Some(handle);
    }

    pub(crate) fn clipboard_detail_platform_handle(&self) -> Option<PlatformWindowHandle> {
        self.clipboard_detail_platform_handle
    }

    pub(crate) fn clipboard_detail_window(
        &self,
    ) -> Option<(AnyWindowHandle, Entity<ClipboardDetailWindow>)> {
        Some((
            self.clipboard_detail_window?,
            self.clipboard_detail_view.clone()?,
        ))
    }

    pub(crate) fn take_clipboard_detail_window(&mut self) -> Option<AnyWindowHandle> {
        self.clipboard_detail_platform_handle = None;
        self.clipboard_detail_view = None;
        self.clipboard_detail_window.take()
    }

    pub(crate) fn set_tray_menu_window(
        &mut self,
        handle: AnyWindowHandle,
        view: Entity<TrayMenuView>,
    ) {
        self.tray_menu_window = Some(handle);
        self.tray_menu_view = Some(view);
    }

    pub(crate) fn set_tray_menu_platform_handle(&mut self, handle: PlatformWindowHandle) {
        self.tray_menu_platform_handle = Some(handle);
    }

    pub(crate) fn tray_menu_platform_handle(&self) -> Option<PlatformWindowHandle> {
        self.tray_menu_platform_handle
    }

    pub(crate) fn tray_menu_window(&self) -> Option<(AnyWindowHandle, Entity<TrayMenuView>)> {
        Some((self.tray_menu_window?, self.tray_menu_view.clone()?))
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

    pub(crate) fn set_launcher_window(
        &mut self,
        handle: AnyWindowHandle,
        view: Entity<LauncherView>,
    ) {
        self.launcher_window = Some(handle);
        self.launcher_view = Some(view);
    }

    pub(crate) fn set_launcher_platform_handle(&mut self, handle: PlatformWindowHandle) {
        self.launcher_platform_handle = Some(handle);
    }

    pub(crate) fn launcher_platform_handle(&self) -> Option<PlatformWindowHandle> {
        self.launcher_platform_handle
    }

    pub(crate) fn launcher_window(&self) -> Option<(AnyWindowHandle, Entity<LauncherView>)> {
        Some((self.launcher_window?, self.launcher_view.clone()?))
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

    pub(crate) fn set_sidebar_window(
        &mut self,
        handle: AnyWindowHandle,
        view: Entity<SidebarView>,
    ) {
        self.sidebar_window = Some(handle);
        self.sidebar_view = Some(view);
    }

    pub(crate) fn set_sidebar_platform_handle(&mut self, handle: PlatformWindowHandle) {
        self.sidebar_platform_handle = Some(handle);
    }

    pub(crate) fn sidebar_platform_handle(&self) -> Option<PlatformWindowHandle> {
        self.sidebar_platform_handle
    }

    pub(crate) fn sidebar_window(&self) -> Option<(AnyWindowHandle, Entity<SidebarView>)> {
        Some((self.sidebar_window?, self.sidebar_view.clone()?))
    }

    pub(crate) fn take_sidebar_window(&mut self) -> Option<AnyWindowHandle> {
        self.sidebar_platform_handle = None;
        self.sidebar_view = None;
        self.sidebar_window.take()
    }
}
