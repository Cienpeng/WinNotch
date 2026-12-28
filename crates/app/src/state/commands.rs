use core_state::{AppCommand, FeatureId, FeatureToggles, NotchState, StateEvent};
use media_smtc::SessionFilterConfig;
use win_platform::HotkeyBindings;

use super::{AppRuntime, CommandOutcome, ConfigSideEffects, log_if_switched_to_idle};

/// Converts [`FeatureToggles`] into the active [`HotkeyBindings`] mask.
pub(crate) const fn hotkey_bindings_for(features: &FeatureToggles) -> HotkeyBindings {
    HotkeyBindings::from_features(features)
}

impl AppRuntime {
    /// Applies an [`AppCommand`], syncs tray items, broadcasts `StateEvent`s, and returns follow-up window action.
    pub(crate) fn apply_command(&mut self, command: AppCommand) -> CommandOutcome {
        match command {
            AppCommand::SetAvoidMode(mode) => {
                if self.state.set_avoid_mode(mode) {
                    self.publish_config_changed();
                    return CommandOutcome::ConfigEffects(Box::new(self.save_only_effects()));
                }
                CommandOutcome::None
            }
            AppCommand::SetIdleMode(mode) => {
                if self.state.set_idle_mode(mode) {
                    self.publish_config_changed();
                    return CommandOutcome::ConfigEffects(Box::new(ConfigSideEffects {
                        save_config: Some(self.state.config().clone()),
                        sync_telemetry: Some(self.state.config().needs_telemetry()),
                        ..Default::default()
                    }));
                }
                CommandOutcome::None
            }
            AppCommand::SetUiScale(scale) => {
                if self.state.set_ui_scale(scale) {
                    self.publish_config_changed();
                    return CommandOutcome::ConfigEffects(Box::new(ConfigSideEffects {
                        save_config: Some(self.state.config().clone()),
                        rescale_notch: true,
                        ..Default::default()
                    }));
                }
                CommandOutcome::None
            }
            AppCommand::SetDarkMode(enabled) => {
                if self.state.set_dark_mode(enabled) {
                    self.publish_config_changed();
                    return CommandOutcome::ConfigEffects(Box::new(ConfigSideEffects {
                        save_config: Some(self.state.config().clone()),
                        sync_dark_mode: Some(enabled),
                        ..Default::default()
                    }));
                }
                CommandOutcome::None
            }
            AppCommand::SetIgnoreBrowserSessions(ignore) => {
                if self.state.set_ignore_browser_sessions(ignore) {
                    self.apply_smtc_filter(ignore);
                    self.publish_config_changed();
                    return CommandOutcome::ConfigEffects(Box::new(self.save_only_effects()));
                }
                CommandOutcome::None
            }
            AppCommand::SetAutoStart(enabled) => {
                if self.state.set_auto_start(enabled) {
                    self.publish_config_changed();
                    return CommandOutcome::ConfigEffects(Box::new(ConfigSideEffects {
                        save_config: Some(self.state.config().clone()),
                        set_autostart: Some(enabled),
                        ..Default::default()
                    }));
                }
                CommandOutcome::None
            }
            AppCommand::SyncAutoStartResult { enabled, error } => {
                let mut effects = ConfigSideEffects::default();
                if self.state.set_auto_start(enabled) {
                    self.publish_config_changed();
                    effects.save_config = Some(self.state.config().clone());
                }
                if let Some(msg) = error {
                    self.event_bus.publish_event(StateEvent::SettingsToast {
                        is_error: true,
                        message: format!("开机自启设置失败：{msg}"),
                    });
                }
                CommandOutcome::ConfigEffects(Box::new(effects))
            }
            AppCommand::SetFeatureEnabled { feature, enabled } => {
                self.apply_feature_toggle(feature, enabled)
            }
            AppCommand::SetPetSkin(skin_id) => {
                if self.state.set_pet_skin(skin_id) {
                    self.publish_config_changed();
                    return CommandOutcome::ConfigEffects(Box::new(self.save_only_effects()));
                }
                CommandOutcome::None
            }
            AppCommand::SetPetShowInMusic(show) => {
                if self.state.set_pet_show_in_music(show) {
                    self.publish_config_changed();
                    return CommandOutcome::ConfigEffects(Box::new(self.save_only_effects()));
                }
                CommandOutcome::None
            }
            AppCommand::SetClipboardMaxItems(limit) => {
                if self.state.set_clipboard_max_items(limit) {
                    let features = *self.state.config().features();
                    self.publish_config_changed();
                    return CommandOutcome::ConfigEffects(Box::new(ConfigSideEffects {
                        save_config: Some(self.state.config().clone()),
                        clipboard_limits: Some((
                            features.clipboard_max_items(),
                            features.clipboard_image_cache_mb(),
                        )),
                        ..Default::default()
                    }));
                }
                CommandOutcome::None
            }
            AppCommand::SetClipboardImageCacheMb(mb) => {
                if self.state.set_clipboard_image_cache_mb(mb) {
                    let features = *self.state.config().features();
                    self.publish_config_changed();
                    return CommandOutcome::ConfigEffects(Box::new(ConfigSideEffects {
                        save_config: Some(self.state.config().clone()),
                        clipboard_limits: Some((
                            features.clipboard_max_items(),
                            features.clipboard_image_cache_mb(),
                        )),
                        ..Default::default()
                    }));
                }
                CommandOutcome::None
            }
            AppCommand::SetHoverActionEnabled { action, enabled } => {
                if self.state.set_hover_action_enabled(action, enabled) {
                    self.publish_config_changed();
                    return CommandOutcome::ConfigEffects(Box::new(self.save_only_effects()));
                }
                CommandOutcome::None
            }
            AppCommand::ResetConfigDefaults => self.apply_reset_defaults(),
            AppCommand::OpenSettings => CommandOutcome::OpenSettings,
            AppCommand::CloseSettings => CommandOutcome::CloseSettings,
            AppCommand::OpenClipboardDetail(text) => CommandOutcome::OpenClipboardDetail(text),
            AppCommand::CloseClipboardDetail => CommandOutcome::CloseClipboardDetail,
            AppCommand::ShowTrayMenu {
                x,
                y,
                from_left_click,
            } => CommandOutcome::ShowTrayMenu {
                x,
                y,
                from_left_click,
            },
            AppCommand::HideTrayMenu => CommandOutcome::HideTrayMenu,
            AppCommand::OpenDataDir => CommandOutcome::OpenDataDir,
            AppCommand::ClearLyricsCache => CommandOutcome::ClearLyricsCache,
            AppCommand::ClearBlackholeHistory => CommandOutcome::ClearBlackholeHistory,
            AppCommand::ClearClipboardHistory => CommandOutcome::ClearClipboardHistory,
            AppCommand::ClearStickyNotes => CommandOutcome::ClearStickyNotes,
            AppCommand::ClearStickerBoard => CommandOutcome::ClearStickerBoard,
            AppCommand::SetNotchState(state) => {
                #[cfg(debug_assertions)]
                if self.state.debug_notch_override().is_some() {
                    self.apply_debug_override(Some(state), "SetNotchState while override active");
                    return CommandOutcome::None;
                }
                let prev = self.state.notch_state();
                if self.state.set_live_notch_state(state) {
                    self.publish_notch_state_change("SetNotchState command", prev);
                }
                CommandOutcome::None
            }
            #[cfg(debug_assertions)]
            AppCommand::SetDebugNotchOverride(override_state) => {
                self.apply_debug_override(override_state, "tray Debug override changed");
                CommandOutcome::None
            }
            AppCommand::SetBlackholeDragActive(active) => {
                let features = self.state.config().features();
                let allowed =
                    features.blackhole() || features.file_lock() || features.sticker_board();
                let target = active && allowed;
                if self.state.set_blackhole_drag_active(target) {
                    self.event_bus
                        .publish_event(StateEvent::BlackholeDragActiveChanged(target));
                }
                CommandOutcome::None
            }
            AppCommand::SyncBlackholeCount(count) => {
                if self.state.set_blackhole_count(count) {
                    self.event_bus
                        .publish_event(StateEvent::BlackholeCountChanged(count));
                }
                CommandOutcome::None
            }
            AppCommand::NotifyBlackholeIngested {
                ingested_count,
                total_count,
            } => {
                self.state.set_blackhole_count(total_count);
                self.event_bus
                    .publish_event(StateEvent::BlackholeCountChanged(total_count));
                self.event_bus
                    .publish_event(StateEvent::BlackholeFilesIngested {
                        ingested_count,
                        total_count,
                    });
                CommandOutcome::None
            }
            AppCommand::StartBlackholeDragOut(paths) => {
                if self.state.set_sidebar_open(false) {
                    self.sync_sidebar_change(false);
                }
                CommandOutcome::StartFileDrag(paths)
            }
            AppCommand::NotifyClipboardChanged => {
                self.event_bus
                    .publish_event(StateEvent::ClipboardHistoryChanged);
                CommandOutcome::None
            }
            AppCommand::NotifyStickyNotesChanged => {
                self.event_bus.publish_event(StateEvent::StickyNotesChanged);
                CommandOutcome::None
            }
            AppCommand::UnpinActiveStickyNote => CommandOutcome::UnpinActiveStickyNote,
            AppCommand::InspectFileLocks(paths) => {
                if !self.state.config().features().file_lock() || paths.is_empty() {
                    return CommandOutcome::None;
                }
                if self.state.set_sidebar_open(true) {
                    self.sync_sidebar_change(true);
                }
                CommandOutcome::InspectFileLocks(paths)
            }
            AppCommand::OpenStickerWindow(id) => {
                if !self.state.config().features().sticker_board() {
                    return CommandOutcome::None;
                }
                CommandOutcome::OpenStickerWindow(id)
            }
            AppCommand::ToggleStickerWindow(id) => CommandOutcome::ToggleStickerWindow(id),
            AppCommand::CloseStickerWindow(id) => CommandOutcome::CloseStickerWindow(id),
            AppCommand::CloseAllStickerWindows => CommandOutcome::CloseAllStickerWindows,
            AppCommand::ToggleLauncher => {
                if !self.state.config().features().launcher() {
                    return CommandOutcome::None;
                }
                let open = self.state.toggle_launcher();
                self.event_bus
                    .publish_event(StateEvent::LauncherVisibilityChanged(open));
                CommandOutcome::LauncherVisibility(open)
            }
            AppCommand::SetLauncherOpen(open) => {
                if open && !self.state.config().features().launcher() {
                    return CommandOutcome::None;
                }
                if !self.state.set_launcher_open(open) {
                    return CommandOutcome::None;
                }
                self.event_bus
                    .publish_event(StateEvent::LauncherVisibilityChanged(open));
                CommandOutcome::LauncherVisibility(open)
            }
            AppCommand::SetLauncherExpanded(expanded) => {
                if self.state.is_launcher_open() {
                    CommandOutcome::ResizeLauncher(expanded)
                } else {
                    CommandOutcome::None
                }
            }
            AppCommand::TogglePinActiveWindow => {
                if !self.state.config().features().pin_window() {
                    return CommandOutcome::None;
                }
                CommandOutcome::TogglePinActiveWindow
            }
            AppCommand::UnpinAllWindows => CommandOutcome::UnpinAllWindows,
            AppCommand::NotifyPinFeedback { kind, message } => {
                self.event_bus
                    .publish_event(StateEvent::PinFeedback { kind, message });
                CommandOutcome::None
            }
            AppCommand::ToggleSidebar => {
                if !self.state.config().features().has_any_sidebar_feature() {
                    return CommandOutcome::None;
                }
                let open = self.state.toggle_sidebar();
                self.sync_sidebar_change(open);
                CommandOutcome::SidebarVisibility(open)
            }
            AppCommand::ToggleSidebarTab(tab) => {
                if !tab.is_enabled(self.state.config().features()) {
                    return CommandOutcome::None;
                }
                CommandOutcome::ToggleSidebarTab(tab)
            }
            AppCommand::SuspendHotkeys => CommandOutcome::SuspendHotkeys,
            AppCommand::ResumeHotkeys => CommandOutcome::ResumeHotkeys,
            AppCommand::ApplyShortcuts {
                shortcuts,
                is_reset,
            } => CommandOutcome::ApplyShortcuts {
                shortcuts,
                is_reset,
            },
            AppCommand::CommitShortcuts(shortcuts) => {
                if self.state.set_shortcuts(shortcuts) {
                    self.publish_config_changed();
                    return CommandOutcome::ConfigEffects(Box::new(self.save_only_effects()));
                }
                CommandOutcome::None
            }
            AppCommand::DismissActiveAgent => CommandOutcome::DismissActiveAgent,
            AppCommand::SetSidebarOpen(open) => {
                if open && !self.state.config().features().has_any_sidebar_feature() {
                    return CommandOutcome::None;
                }
                if !self.state.set_sidebar_open(open) {
                    return CommandOutcome::None;
                }
                self.sync_sidebar_change(open);
                CommandOutcome::SidebarVisibility(open)
            }
            AppCommand::Quit => {
                self.finalize_quit();
                CommandOutcome::Quit
            }
        }
    }

    /// Flushes staged config state and tears down background services right before `app_cx.quit()`.
    ///
    /// Callers must commit pending `SettingsWindow` inputs BEFORE calling this method so
    /// uncommitted edits are persisted to `config.toml`.
    pub(crate) fn finalize_quit(&mut self) {
        self.quitting = true;
        self.config_save_task.take();
        if let Some(cfg) = self.pending_config_save.take()
            && let Err(err) = cfg.save_default()
        {
            tracing::warn!(?err, "[config] failed to flush pending config.toml on quit");
        }
        self.clipboard_watcher_guard.take();
        self.telemetry_service.set_enabled(false);
        self.agent_runtime.shutdown();
        self.hotkey_guard.take();
        self.pin_window_handle.take();
        self.pin_window_guard.take();
        self.everything_client.take();
        self.launcher_service.take();
        self.lyric_controller.take();
        self.media_controller.take();
        self.blackhole_service.take();
        self.clipboard_service.take();
        self.sticky_note_service.take();
        self.sticker_board_service.take();
        self.plugins_db.take();
        self.tray.take();
        self.event_bus.publish_event(StateEvent::QuitRequested);
    }

    fn apply_feature_toggle(&mut self, feature: FeatureId, enabled: bool) -> CommandOutcome {
        let prev_notch_state = self.state.notch_state();
        if !self.state.set_feature_enabled(feature, enabled) {
            return CommandOutcome::None;
        }
        let features = *self.state.config().features();
        let mut effects = ConfigSideEffects {
            save_config: Some(self.state.config().clone()),
            sync_hotkeys: Some(hotkey_bindings_for(&features)),
            ..Default::default()
        };

        if !enabled {
            match feature {
                FeatureId::Launcher => {
                    if self.state.set_launcher_open(false) {
                        self.event_bus
                            .publish_event(StateEvent::LauncherVisibilityChanged(false));
                    }
                    effects.hide_launcher = true;
                    effects.destroy_launcher = true;
                    effects.stop_launcher_service = true;
                }
                FeatureId::PinWindow => {
                    effects.stop_pin_service = true;
                }
                FeatureId::Blackhole => {
                    self.clear_drop_drag_if_none(&features);
                    effects.stop_blackhole_service = true;
                }
                FeatureId::FileLock => {
                    self.clear_drop_drag_if_none(&features);
                }
                FeatureId::Clipboard => {
                    effects.stop_clipboard_service = true;
                }
                FeatureId::StickyNote => {
                    effects.stop_sticky_note_service = true;
                }
                FeatureId::StickerBoard => {
                    self.clear_drop_drag_if_none(&features);
                    effects.close_all_stickers = true;
                    effects.stop_sticker_board_service = true;
                }
                FeatureId::Pet => {}
                FeatureId::AgentStatus => {}
                FeatureId::MediaLyrics => {
                    effects.stop_media_service = true;
                    self.reapply_live_media_with_prev(prev_notch_state);
                }
            }
            if !features.has_any_sidebar_feature() {
                if self.state.set_sidebar_open(false) {
                    self.sync_sidebar_change(false);
                }
                effects.hide_sidebar = true;
                effects.destroy_sidebar = true;
            }
        } else {
            match feature {
                FeatureId::MediaLyrics => {
                    if let Some(ctrl) = &self.media_controller {
                        let _ = ctrl.set_paused(false);
                    }
                    effects.ensure_media_service = true;
                    self.reapply_live_media_with_prev(prev_notch_state);
                }
                FeatureId::Blackhole => effects.ensure_blackhole_service = true,
                FeatureId::Clipboard => {
                    if let Some(guard) = &self.clipboard_watcher_guard {
                        guard.set_enabled(true);
                    }
                    effects.ensure_clipboard_service = true;
                }
                FeatureId::StickyNote => effects.ensure_sticky_note_service = true,
                FeatureId::StickerBoard => effects.ensure_sticker_board_service = true,
                FeatureId::Launcher => effects.ensure_launcher_service = true,
                FeatureId::PinWindow => effects.ensure_pin_service = true,
                FeatureId::FileLock | FeatureId::Pet | FeatureId::AgentStatus => {}
            }
        }
        if feature == FeatureId::Pet {
            effects.sync_telemetry = Some(self.state.config().needs_telemetry());
        }
        if feature == FeatureId::AgentStatus {
            effects.sync_agent_server = Some(enabled);
        }

        self.publish_config_changed();
        CommandOutcome::ConfigEffects(Box::new(effects))
    }

    fn clear_drop_drag_if_none(&mut self, features: &FeatureToggles) {
        let any_drop = features.blackhole() || features.file_lock() || features.sticker_board();
        if !any_drop && self.state.set_blackhole_drag_active(false) {
            self.event_bus
                .publish_event(StateEvent::BlackholeDragActiveChanged(false));
        }
    }

    fn apply_reset_defaults(&mut self) -> CommandOutcome {
        let prev_auto_start = self.state.config().auto_start();
        let prev_shortcuts = self.state.config().shortcuts().clone();
        let prev_notch_state = self.state.notch_state();
        let changed = self.state.reset_config_defaults();
        let cfg = self.state.config().clone();
        let features = *cfg.features();
        self.apply_smtc_filter(cfg.ignore_browser_sessions());
        if let Some(ctrl) = &self.media_controller {
            let _ = ctrl.set_paused(!features.media_lyrics());
        }
        if let Some(guard) = &self.clipboard_watcher_guard {
            guard.set_enabled(features.clipboard());
        }
        self.reapply_live_media_with_prev(prev_notch_state);
        if changed {
            self.publish_config_changed();
        }
        self.event_bus.publish_event(StateEvent::SettingsToast {
            is_error: false,
            message: "已恢复默认设置".to_owned(),
        });
        CommandOutcome::ConfigEffects(Box::new(ConfigSideEffects {
            save_config: changed.then_some(cfg.clone()),
            sync_hotkeys: Some(hotkey_bindings_for(&features)),
            apply_shortcuts: Some((cfg.shortcuts().clone(), prev_shortcuts)),
            clipboard_limits: changed.then_some((
                features.clipboard_max_items(),
                features.clipboard_image_cache_mb(),
            )),
            rescale_notch: true,
            sync_dark_mode: Some(cfg.dark_mode()),
            set_autostart: prev_auto_start.then_some(false),
            sync_telemetry: Some(cfg.needs_telemetry()),
            sync_agent_server: Some(features.agent_status()),
            ensure_media_service: features.media_lyrics(),
            stop_media_service: !features.media_lyrics(),
            ensure_blackhole_service: features.blackhole(),
            stop_blackhole_service: !features.blackhole(),
            ensure_clipboard_service: features.clipboard(),
            stop_clipboard_service: !features.clipboard(),
            ensure_sticky_note_service: features.sticky_note(),
            stop_sticky_note_service: !features.sticky_note(),
            ensure_sticker_board_service: features.sticker_board(),
            stop_sticker_board_service: !features.sticker_board(),
            ensure_launcher_service: features.launcher(),
            stop_launcher_service: !features.launcher(),
            destroy_launcher: !features.launcher(),
            ensure_pin_service: features.pin_window(),
            stop_pin_service: !features.pin_window(),
            close_all_stickers: !features.sticker_board(),
            ..Default::default()
        }))
    }

    fn save_only_effects(&self) -> ConfigSideEffects {
        ConfigSideEffects {
            save_config: Some(self.state.config().clone()),
            ..Default::default()
        }
    }

    fn apply_smtc_filter(&self, ignore: bool) {
        if let Some(ctrl) = &self.media_controller {
            let filter = SessionFilterConfig::new().with_ignore_browser_sessions(ignore);
            if let Err(err) = ctrl.set_filter_config(filter) {
                tracing::warn!(?err, "failed to update SMTC browser filter config");
            }
        }
    }

    fn publish_config_changed(&self) {
        self.event_bus
            .publish_event(StateEvent::ConfigChanged(self.state.config().clone()));
    }

    #[cfg(debug_assertions)]
    fn apply_debug_override(&mut self, override_state: Option<NotchState>, reason: &'static str) {
        let prev = self.state.notch_state();
        if !self.state.set_debug_notch_override(override_state) {
            return;
        }
        self.event_bus
            .publish_event(StateEvent::DebugNotchOverrideChanged(override_state));
        if self.state.notch_state() != prev {
            self.publish_notch_state_change(reason, prev);
        }
    }

    fn publish_notch_state_change(&self, reason: &'static str, prev: NotchState) {
        let next = self.state.notch_state();
        log_if_switched_to_idle(reason, prev, next);
        self.event_bus
            .publish_event(StateEvent::NotchStateChanged(next));
    }

    fn sync_sidebar_change(&self, open: bool) {
        self.event_bus
            .publish_event(StateEvent::SidebarVisibilityChanged(open));
    }
}
