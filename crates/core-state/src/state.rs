use serde::{Deserialize, Serialize};

use crate::{AppConfig, AvoidMode, FeatureId, HoverAction, IdleMode, ShortcutsConfig, UiScale};

/// Conflict-avoidance presentation stage driven by `win-platform` and consumed by `notch_win`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum NotchAvoidStage {
    #[default]
    Visible,
    HoverExpanded,
    GhostRetracted,
    DragWake,
    FullscreenHidden,
}

/// Visual state placeholder for `notch_win` across media and standby modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum NotchState {
    #[default]
    Idle,
    MediaPlaying,
    MediaPaused,
    MediaExpanded,
    Hidden,
}

impl NotchState {
    /// Returns a concise Chinese/English label for debug menus and diagnostics.
    #[cfg(debug_assertions)]
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "待机 (Idle)",
            Self::MediaPlaying => "播放中 (MediaPlaying)",
            Self::MediaPaused => "已暂停 (MediaPaused)",
            Self::MediaExpanded => "悬停展开 (MediaExpanded)",
            Self::Hidden => "隐藏 (Hidden)",
        }
    }
}

/// Central application state synchronized across windows via `EventBus`.
#[derive(Debug, Clone, Default)]
pub struct AppState {
    config: AppConfig,
    live_notch_state: NotchState,
    #[cfg(debug_assertions)]
    debug_notch_override: Option<NotchState>,
    avoid_stage: NotchAvoidStage,
    sidebar_open: bool,
    launcher_open: bool,
    blackhole_count: usize,
    blackhole_drag_active: bool,
}

impl AppState {
    /// Creates a default `AppState` with `sidebar_win` closed.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an `AppState` initialized from a loaded [`AppConfig`].
    pub fn with_config(config: AppConfig) -> Self {
        Self {
            config,
            ..Self::default()
        }
    }

    /// Returns the current application configuration.
    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    /// Returns the effective notch visual state (debug override if set, otherwise live SMTC state
    /// gated by the `media_lyrics` feature toggle).
    pub fn notch_state(&self) -> NotchState {
        #[cfg(debug_assertions)]
        if let Some(ov) = self.debug_notch_override {
            if !self.config.features().media_lyrics()
                && matches!(
                    ov,
                    NotchState::MediaPlaying | NotchState::MediaPaused | NotchState::MediaExpanded
                )
            {
                return NotchState::Idle;
            }
            return ov;
        }
        if !self.config.features().media_lyrics() {
            return NotchState::Idle;
        }
        self.live_notch_state
    }

    /// Returns the active debug notch override, or `None` when running in live SMTC mode.
    #[cfg(debug_assertions)]
    pub fn debug_notch_override(&self) -> Option<NotchState> {
        self.debug_notch_override
    }

    /// Returns the current top-edge conflict-avoidance stage.
    pub fn avoid_stage(&self) -> NotchAvoidStage {
        self.avoid_stage
    }

    /// Returns whether the sidebar drawer is currently open.
    pub fn is_sidebar_open(&self) -> bool {
        self.sidebar_open
    }

    /// Returns whether the central launcher window is currently open.
    pub fn is_launcher_open(&self) -> bool {
        self.launcher_open
    }

    /// Returns the total number of indexed entries currently in the File Blackhole.
    pub fn blackhole_count(&self) -> usize {
        self.blackhole_count
    }

    /// Returns whether an OLE file drag is currently hovering inside the drop target.
    pub fn is_blackhole_drag_active(&self) -> bool {
        self.blackhole_drag_active
    }

    /// Updates the conflict-avoidance mode, returning `true` if it changed.
    pub fn set_avoid_mode(&mut self, mode: AvoidMode) -> bool {
        if self.config.avoid_mode() == mode {
            return false;
        }
        self.config.set_avoid_mode(mode);
        true
    }

    /// Updates the idle display mode, returning `true` if it changed.
    pub fn set_idle_mode(&mut self, mode: IdleMode) -> bool {
        if self.config.idle_mode() == mode {
            return false;
        }
        self.config.set_idle_mode(mode);
        true
    }

    /// Updates the UI scale, returning `true` if it changed.
    pub fn set_ui_scale(&mut self, scale: UiScale) -> bool {
        if self.config.ui_scale() == scale {
            return false;
        }
        self.config.set_ui_scale(scale);
        true
    }

    /// Updates whether dark mode is enabled, returning `true` if it changed.
    pub fn set_dark_mode(&mut self, enabled: bool) -> bool {
        if self.config.dark_mode() == enabled {
            return false;
        }
        self.config.set_dark_mode(enabled);
        true
    }

    /// Updates whether browser SMTC sessions are ignored, returning `true` if it changed.
    pub fn set_ignore_browser_sessions(&mut self, ignore: bool) -> bool {
        if self.config.ignore_browser_sessions() == ignore {
            return false;
        }
        self.config.set_ignore_browser_sessions(ignore);
        true
    }

    /// Updates whether launch-at-login is enabled, returning `true` if it changed.
    pub fn set_auto_start(&mut self, enabled: bool) -> bool {
        if self.config.auto_start() == enabled {
            return false;
        }
        self.config.set_auto_start(enabled);
        true
    }

    /// Updates a feature module toggle, returning `true` if it changed.
    pub fn set_feature_enabled(&mut self, feature: FeatureId, enabled: bool) -> bool {
        self.config.features_mut().set_enabled(feature, enabled)
    }

    /// Updates the desktop pet skin ID, returning `true` if it changed.
    pub fn set_pet_skin(&mut self, skin_id: String) -> bool {
        self.config.pet_mut().set_skin_id(skin_id)
    }

    /// Updates whether the pet replaces the left spectrum during playback.
    pub fn set_pet_show_in_music(&mut self, show: bool) -> bool {
        self.config.pet_mut().set_show_in_music(show)
    }

    /// Updates the clipboard history item limit (clamped to `1..=500`), returning `true` if changed.
    pub fn set_clipboard_max_items(&mut self, value: usize) -> bool {
        self.config.features_mut().set_clipboard_max_items(value)
    }

    /// Updates the clipboard image disk cache budget in MiB (clamped to `1..=200`), returning `true` if changed.
    pub fn set_clipboard_image_cache_mb(&mut self, value: u64) -> bool {
        self.config
            .features_mut()
            .set_clipboard_image_cache_mb(value)
    }

    /// Updates a standby notch hover action toggle, returning `true` if it changed.
    pub fn set_hover_action_enabled(&mut self, action: HoverAction, enabled: bool) -> bool {
        self.config.hover_mut().set_selected(action, enabled)
    }

    /// Replaces global shortcuts configuration, returning `true` if any binding changed.
    pub fn set_shortcuts(&mut self, shortcuts: ShortcutsConfig) -> bool {
        if *self.config.shortcuts() == shortcuts {
            return false;
        }
        self.config.set_shortcuts(shortcuts);
        true
    }

    /// Resets `AppConfig` back to defaults, returning `true` if any field changed.
    pub fn reset_config_defaults(&mut self) -> bool {
        let defaults = AppConfig::default();
        if self.config == defaults {
            return false;
        }
        self.config = defaults;
        true
    }

    /// Updates the top-edge conflict-avoidance stage, returning `true` if it changed.
    pub fn set_avoid_stage(&mut self, stage: NotchAvoidStage) -> bool {
        if self.avoid_stage == stage {
            return false;
        }
        self.avoid_stage = stage;
        true
    }

    /// Updates the live SMTC-driven notch state, returning `true` if the effective state changed.
    pub fn set_live_notch_state(&mut self, state: NotchState) -> bool {
        let prev = self.notch_state();
        self.live_notch_state = state;
        self.notch_state() != prev
    }

    /// Updates the manual debug notch override, returning `true` if the override changed.
    #[cfg(debug_assertions)]
    pub fn set_debug_notch_override(&mut self, override_state: Option<NotchState>) -> bool {
        if self.debug_notch_override == override_state {
            return false;
        }
        self.debug_notch_override = override_state;
        true
    }

    /// Updates the live notch visual state, returning `true` if the effective state changed.
    pub fn set_notch_state(&mut self, state: NotchState) -> bool {
        self.set_live_notch_state(state)
    }

    /// Sets sidebar visibility, returning `true` if it changed.
    pub fn set_sidebar_open(&mut self, open: bool) -> bool {
        if self.sidebar_open == open {
            return false;
        }
        self.sidebar_open = open;
        true
    }

    /// Toggles sidebar visibility and returns the new open state.
    pub fn toggle_sidebar(&mut self) -> bool {
        self.sidebar_open = !self.sidebar_open;
        self.sidebar_open
    }

    /// Sets central launcher visibility, returning `true` if it changed.
    pub fn set_launcher_open(&mut self, open: bool) -> bool {
        if self.launcher_open == open {
            return false;
        }
        self.launcher_open = open;
        true
    }

    /// Toggles central launcher visibility and returns the new open state.
    pub fn toggle_launcher(&mut self) -> bool {
        self.launcher_open = !self.launcher_open;
        self.launcher_open
    }

    /// Updates the stashed File Blackhole count, returning `true` if it changed.
    pub fn set_blackhole_count(&mut self, count: usize) -> bool {
        if self.blackhole_count == count {
            return false;
        }
        self.blackhole_count = count;
        true
    }

    /// Updates whether an OLE file drag is hovering over `notch_win`, returning `true` if changed.
    pub fn set_blackhole_drag_active(&mut self, active: bool) -> bool {
        if self.blackhole_drag_active == active {
            return false;
        }
        self.blackhole_drag_active = active;
        true
    }
}

#[cfg(test)]
#[path = "../../../tests/core_state/state_tests.rs"]
mod tests;
