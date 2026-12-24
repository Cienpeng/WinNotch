use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::FeatureToggles;

/// Valid interactive actions exposed in the no-music notch hover bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HoverAction {
    Launcher,
    Sidebar,
    Settings,
}

impl HoverAction {
    /// Canonical display order for hover actions.
    pub const ALL: [Self; 3] = [Self::Launcher, Self::Sidebar, Self::Settings];

    /// Concise Chinese label rendered on notch chips and settings rows.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Launcher => "快捷搜索",
            Self::Sidebar => "侧边栏",
            Self::Settings => "设置",
        }
    }

    /// Concise description shown in the Settings Center.
    pub const fn description(self) -> &'static str {
        match self {
            Self::Launcher => "呼出中央快捷搜索面板 (Alt+Space)",
            Self::Sidebar => "展开右侧侧边栏抽屉 (Alt+\\)",
            Self::Settings => "打开 WinNotch 独立设置中心",
        }
    }

    /// Returns `true` if the backing feature required by this action is currently enabled.
    pub const fn is_available_under(self, features: &FeatureToggles) -> bool {
        match self {
            Self::Launcher => features.launcher(),
            Self::Sidebar => features.has_any_sidebar_feature(),
            Self::Settings => true,
        }
    }

    /// Explains why this hover action is temporarily disabled under `features`, if applicable.
    pub const fn disabled_reason(self, features: &FeatureToggles) -> Option<&'static str> {
        if self.is_available_under(features) {
            return None;
        }
        match self {
            Self::Launcher => Some("快捷搜索已在“功能模块”中关闭"),
            Self::Sidebar => Some("文件黑洞、语义剪贴板、贴一贴、锁死侦探与贴图板均已关闭"),
            Self::Settings => None,
        }
    }
}

fn default_hover_actions() -> Vec<HoverAction> {
    HoverAction::ALL.to_vec()
}

const BIT_LAUNCHER: u8 = 1 << 0;
const BIT_SIDEBAR: u8 = 1 << 1;
const BIT_SETTINGS: u8 = 1 << 2;
const ALL_BITS: u8 = BIT_LAUNCHER | BIT_SIDEBAR | BIT_SETTINGS;

const fn action_bit(action: HoverAction) -> u8 {
    match action {
        HoverAction::Launcher => BIT_LAUNCHER,
        HoverAction::Sidebar => BIT_SIDEBAR,
        HoverAction::Settings => BIT_SETTINGS,
    }
}

/// Configuration for the standby (no-music) notch hover action bar.
/// Stored internally as a `u8` bitmask (`Copy`, zero heap allocation) while serializing to the
/// existing TOML `actions = [...]` array format for full backwards compatibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoverConfig {
    mask: u8,
}

#[derive(Serialize, Deserialize)]
struct HoverConfigToml {
    #[serde(default = "default_hover_actions")]
    actions: Vec<HoverAction>,
}

impl Serialize for HoverConfig {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let actions: Vec<HoverAction> = HoverAction::ALL
            .into_iter()
            .filter(|a| self.is_selected(*a))
            .collect();
        HoverConfigToml { actions }.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for HoverConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = HoverConfigToml::deserialize(deserializer)?;
        let mut mask = 0u8;
        for action in raw.actions {
            mask |= action_bit(action);
        }
        Ok(Self { mask })
    }
}

impl Default for HoverConfig {
    fn default() -> Self {
        Self { mask: ALL_BITS }
    }
}

impl HoverConfig {
    /// Creates a [`HoverConfig`] containing all supported actions in canonical order.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` if `action` is selected by the user.
    pub const fn is_selected(&self, action: HoverAction) -> bool {
        (self.mask & action_bit(action)) != 0
    }

    /// Enables or disables `action` while keeping canonical order and deduplicating.
    ///
    /// Returns `true` if the selection changed.
    pub fn set_selected(&mut self, action: HoverAction, enabled: bool) -> bool {
        let bit = action_bit(action);
        let next = if enabled {
            self.mask | bit
        } else {
            self.mask & !bit
        };
        if next == self.mask {
            return false;
        }
        self.mask = next;
        true
    }

    /// Returns the canonical, deduplicated list of actions enabled AND backed by active features.
    pub fn effective_actions(&self, features: &FeatureToggles) -> Vec<HoverAction> {
        HoverAction::ALL
            .into_iter()
            .filter(|action| self.is_selected(*action) && action.is_available_under(features))
            .collect()
    }
}
