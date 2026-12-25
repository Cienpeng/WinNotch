use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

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

/// Minimum UI scale in tenths (`0.8`).
pub const UI_SCALE_MIN_TENTHS: u8 = 8;
/// Maximum UI scale in tenths (`1.5`).
pub const UI_SCALE_MAX_TENTHS: u8 = 15;
/// Default UI scale in tenths (`1.0`).
pub const UI_SCALE_DEFAULT_TENTHS: u8 = 10;
/// Minimum UI scale factor (`0.8`).
pub const UI_SCALE_MIN_FACTOR: f32 = 0.8;
/// Maximum UI scale factor (`1.5`).
pub const UI_SCALE_MAX_FACTOR: f32 = 1.5;
/// Step increment for UI scale adjustments (`0.1`).
pub const UI_SCALE_STEP: f32 = 0.1;

/// Validated UI scale factor in `0.8..=1.5` with `0.1` step granularity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UiScale(u8);

impl Default for UiScale {
    fn default() -> Self {
        Self(UI_SCALE_DEFAULT_TENTHS)
    }
}

impl UiScale {
    /// Minimum allowed UI scale (`0.8`).
    pub const MIN: Self = Self(UI_SCALE_MIN_TENTHS);
    /// Maximum allowed UI scale (`1.5`).
    pub const MAX: Self = Self(UI_SCALE_MAX_TENTHS);

    /// All supported `0.1`-step scale values in ascending order (`0.8`..=`1.5`).
    pub const ALL: [Self; 8] = [
        Self(8),
        Self(9),
        Self(10),
        Self(11),
        Self(12),
        Self(13),
        Self(14),
        Self(15),
    ];

    /// Creates a [`UiScale`] from tenths, clamped to `8..=15` (`0.8..=1.5`).
    pub const fn from_tenths(tenths: u8) -> Self {
        if tenths < UI_SCALE_MIN_TENTHS {
            Self(UI_SCALE_MIN_TENTHS)
        } else if tenths > UI_SCALE_MAX_TENTHS {
            Self(UI_SCALE_MAX_TENTHS)
        } else {
            Self(tenths)
        }
    }

    /// Creates a [`UiScale`] from a floating-point factor, snapping to the nearest `0.1` within `0.8..=1.5`.
    pub fn from_factor(factor: f32) -> Self {
        if !factor.is_finite() {
            return Self::default();
        }
        let clamped = factor.clamp(UI_SCALE_MIN_FACTOR, UI_SCALE_MAX_FACTOR);
        let tenths = (clamped * 10.0).round() as u8;
        Self::from_tenths(tenths)
    }

    /// Returns the scale value in tenths (`8..=15`).
    pub const fn tenths(self) -> u8 {
        self.0
    }

    /// Numeric scaling factor applied to baseline logical UI dimensions.
    pub fn factor(self) -> f32 {
        f32::from(self.0) / 10.0
    }

    /// Steps up by `0.1`, saturating at [`Self::MAX`] (`1.5`).
    pub const fn increment(self) -> Self {
        Self::from_tenths(self.0.saturating_add(1))
    }

    /// Steps down by `0.1`, saturating at [`Self::MIN`] (`0.8`).
    pub const fn decrement(self) -> Self {
        Self::from_tenths(self.0.saturating_sub(1))
    }

    /// Formats the numeric value with one decimal digit (e.g., `"1.0"`).
    pub fn format_value(self) -> String {
        format!("{}.{}", self.0 / 10, self.0 % 10)
    }

    /// Concise display label with `x` suffix for menus (e.g., `"1.0x"`).
    pub fn label(self) -> String {
        format!("{}.{}x", self.0 / 10, self.0 % 10)
    }
}

impl fmt::Display for UiScale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.0 / 10, self.0 % 10)
    }
}

impl Serialize for UiScale {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_f64(f64::from(self.0) / 10.0)
    }
}

impl<'de> Deserialize<'de> for UiScale {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct UiScaleVisitor;

        impl<'de> de::Visitor<'de> for UiScaleVisitor {
            type Value = UiScale;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter
                    .write_str("a UI scale number between 0.8 and 1.5 or a legacy scale preset")
            }

            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
                Ok(UiScale::from_factor(v as f32))
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(UiScale::from_factor(v as f32))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(UiScale::from_factor(v as f32))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                let trimmed = v.trim();
                match trimmed {
                    "X090" => Ok(UiScale::from_tenths(9)),
                    "X100" => Ok(UiScale::from_tenths(10)),
                    "X115" => Ok(UiScale::from_tenths(12)),
                    "X130" => Ok(UiScale::from_tenths(13)),
                    other => {
                        let numeric = other.strip_suffix(['x', 'X']).unwrap_or(other);
                        numeric
                            .parse::<f32>()
                            .map(UiScale::from_factor)
                            .map_err(|_| de::Error::invalid_value(de::Unexpected::Str(v), &self))
                    }
                }
            }
        }

        deserializer.deserialize_any(UiScaleVisitor)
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
    #[serde(default)]
    dark_mode: bool,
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
            dark_mode: false,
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

    /// Returns the active UI scale (`0.8..=1.5`, step `0.1`).
    pub fn ui_scale(&self) -> UiScale {
        self.ui_scale
    }

    /// Updates the UI scale in place.
    pub fn set_ui_scale(&mut self, scale: UiScale) {
        self.ui_scale = scale;
    }

    /// Returns whether dark mode is enabled for the sidebar and settings windows.
    pub fn dark_mode(&self) -> bool {
        self.dark_mode
    }

    /// Updates whether dark mode is enabled.
    pub fn set_dark_mode(&mut self, enabled: bool) {
        self.dark_mode = enabled;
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
