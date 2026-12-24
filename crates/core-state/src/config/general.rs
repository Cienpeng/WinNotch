use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}

/// Top-edge conflict-avoidance strategy for `notch_win`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AvoidMode {
    /// Always remain visible on top; hover > 150ms expands interactions.
    AlwaysVisible,
    /// Retract/fade when the pointer approaches unless `Alt` is held.
    GhostAvoid,
    /// Switch automatically between `AlwaysVisible` and `GhostAvoid` based on foreground maximization.
    #[default]
    Smart,
}

impl AvoidMode {
    /// All supported avoidance modes in display order.
    pub const ALL: [Self; 3] = [Self::Smart, Self::AlwaysVisible, Self::GhostAvoid];

    /// Returns a concise Chinese display label for UI and tray menus.
    pub fn label(self) -> &'static str {
        match self {
            Self::AlwaysVisible => "常驻显示",
            Self::GhostAvoid => "幽灵避让",
            Self::Smart => "智能避让",
        }
    }
}

/// Visual presentation mode when no active media session exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum IdleMode {
    /// Compact hardware pill showing clock and status badges.
    #[default]
    MinimalNotch,
    /// Retract cleanly into the top edge until triggered.
    AutoHide,
    /// Show minimal system telemetry strip.
    SystemBar,
}

impl IdleMode {
    /// All supported idle display modes in display order.
    pub const ALL: [Self; 3] = [Self::MinimalNotch, Self::AutoHide, Self::SystemBar];

    /// Returns a concise Chinese display label for UI and tray menus.
    pub fn label(self) -> &'static str {
        match self {
            Self::MinimalNotch => "极简刘海",
            Self::AutoHide => "自动隐藏",
            Self::SystemBar => "系统状态栏",
        }
    }
}

/// Discrete UI scale presets for `notch_win` dimensions and hit regions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiScale {
    X090,
    #[default]
    X100,
    X115,
    X130,
}

impl UiScale {
    /// All supported scale presets in ascending order.
    pub const ALL: [Self; 4] = [Self::X090, Self::X100, Self::X115, Self::X130];

    /// Numeric scaling factor applied to baseline logical notch dimensions.
    pub fn factor(self) -> f32 {
        match self {
            Self::X090 => 0.9,
            Self::X100 => 1.0,
            Self::X115 => 1.15,
            Self::X130 => 1.3,
        }
    }

    /// Concise display label for UI and tray menus.
    pub fn label(self) -> &'static str {
        match self {
            Self::X090 => "0.9x",
            Self::X100 => "1.0x",
            Self::X115 => "1.15x",
            Self::X130 => "1.3x",
        }
    }
}

/// General appearance and startup settings persisted at the root of `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneralConfig {
    #[serde(default)]
    avoid_mode: AvoidMode,
    #[serde(default)]
    idle_mode: IdleMode,
    #[serde(default)]
    ui_scale: UiScale,
    #[serde(default = "default_true")]
    ignore_browser_sessions: bool,
    #[serde(default)]
    auto_start: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            avoid_mode: AvoidMode::default(),
            idle_mode: IdleMode::default(),
            ui_scale: UiScale::default(),
            ignore_browser_sessions: default_true(),
            auto_start: false,
        }
    }
}

impl GeneralConfig {
    /// Returns the configured top-edge conflict-avoidance mode.
    pub fn avoid_mode(&self) -> AvoidMode {
        self.avoid_mode
    }

    /// Updates the conflict-avoidance mode in place.
    pub fn set_avoid_mode(&mut self, mode: AvoidMode) {
        self.avoid_mode = mode;
    }

    /// Returns the configured idle display mode.
    pub fn idle_mode(&self) -> IdleMode {
        self.idle_mode
    }

    /// Updates the idle display mode in place.
    pub fn set_idle_mode(&mut self, mode: IdleMode) {
        self.idle_mode = mode;
    }

    /// Returns the active discrete UI scale preset.
    pub fn ui_scale(&self) -> UiScale {
        self.ui_scale
    }

    /// Updates the UI scale preset in place.
    pub fn set_ui_scale(&mut self, scale: UiScale) {
        self.ui_scale = scale;
    }

    /// Returns whether non-music browser SMTC sessions should be ignored.
    pub fn ignore_browser_sessions(&self) -> bool {
        self.ignore_browser_sessions
    }

    /// Updates whether non-music browser SMTC sessions should be ignored.
    pub fn set_ignore_browser_sessions(&mut self, ignore: bool) {
        self.ignore_browser_sessions = ignore;
    }

    /// Returns whether launch-at-login via the Windows `Run` key is enabled.
    pub fn auto_start(&self) -> bool {
        self.auto_start
    }

    /// Updates whether launch-at-login is enabled.
    pub fn set_auto_start(&mut self, enabled: bool) {
        self.auto_start = enabled;
    }
}
