use serde::{Deserialize, Deserializer, Serialize};

/// Minimum allowed clipboard history entry count.
pub const CLIPBOARD_MIN_ITEMS: usize = 1;
/// Maximum allowed clipboard history entry count.
pub const CLIPBOARD_MAX_ITEMS: usize = 500;
/// Default clipboard history entry count.
pub const CLIPBOARD_DEFAULT_ITEMS: usize = 100;

/// Minimum allowed clipboard image disk cache budget in MiB.
pub const CLIPBOARD_MIN_IMAGE_CACHE_MB: u64 = 1;
/// Maximum allowed clipboard image disk cache budget in MiB.
pub const CLIPBOARD_MAX_IMAGE_CACHE_MB: u64 = 200;
/// Default clipboard image disk cache budget in MiB.
pub const CLIPBOARD_DEFAULT_IMAGE_CACHE_MB: u64 = 100;

fn default_true() -> bool {
    true
}

const fn default_clipboard_max_items() -> usize {
    CLIPBOARD_DEFAULT_ITEMS
}

const fn default_clipboard_image_cache_mb() -> u64 {
    CLIPBOARD_DEFAULT_IMAGE_CACHE_MB
}

fn deserialize_clipboard_max_items<'de, D>(deserializer: D) -> Result<usize, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = usize::deserialize(deserializer)?;
    Ok(raw.clamp(CLIPBOARD_MIN_ITEMS, CLIPBOARD_MAX_ITEMS))
}

fn deserialize_clipboard_image_cache_mb<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = u64::deserialize(deserializer)?;
    Ok(raw.clamp(CLIPBOARD_MIN_IMAGE_CACHE_MB, CLIPBOARD_MAX_IMAGE_CACHE_MB))
}

/// Top-level feature modules that can be toggled on/off at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FeatureId {
    MediaLyrics,
    Blackhole,
    Clipboard,
    Launcher,
    PinWindow,
    Pet,
    AgentStatus,
    StickyNote,
    FileLock,
    StickerBoard,
}

impl FeatureId {
    /// All configurable feature modules in display order.
    pub const ALL: [Self; 10] = [
        Self::MediaLyrics,
        Self::Blackhole,
        Self::Clipboard,
        Self::Launcher,
        Self::PinWindow,
        Self::Pet,
        Self::AgentStatus,
        Self::StickyNote,
        Self::FileLock,
        Self::StickerBoard,
    ];

    /// Concise Chinese display title for UI labels.
    pub const fn label(self) -> &'static str {
        match self {
            Self::MediaLyrics => "音乐与歌词",
            Self::Blackhole => "文件黑洞",
            Self::Clipboard => "语义剪贴板",
            Self::Launcher => "快捷搜索",
            Self::PinWindow => "窗口置顶",
            Self::Pet => "桌面宠物",
            Self::AgentStatus => "Agent 状态监控",
            Self::StickyNote => "贴一贴",
            Self::FileLock => "锁死侦探",
            Self::StickerBoard => "贴图板",
        }
    }
}

/// Navigation tabs exposed by `sidebar_win`, each backed by a toggleable feature module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SidebarTab {
    #[default]
    Blackhole,
    Clipboard,
    StickyNote,
    FileLock,
    StickerBoard,
}

impl SidebarTab {
    /// All sidebar tabs in Activity Bar rail order.
    pub const ALL: [Self; 5] = [
        Self::Blackhole,
        Self::Clipboard,
        Self::StickyNote,
        Self::FileLock,
        Self::StickerBoard,
    ];

    /// Concise Chinese display title for sidebar headers and tooltips.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Blackhole => "文件黑洞",
            Self::Clipboard => "语义剪贴板",
            Self::StickyNote => "贴一贴",
            Self::FileLock => "锁死侦探",
            Self::StickerBoard => "贴图板",
        }
    }

    /// Returns the backing [`FeatureId`] controlling whether this sidebar tab is enabled.
    pub const fn feature_id(self) -> FeatureId {
        match self {
            Self::Blackhole => FeatureId::Blackhole,
            Self::Clipboard => FeatureId::Clipboard,
            Self::StickyNote => FeatureId::StickyNote,
            Self::FileLock => FeatureId::FileLock,
            Self::StickerBoard => FeatureId::StickerBoard,
        }
    }

    /// Returns the global [`crate::ShortcutId`] that opens or toggles this sidebar tab.
    pub const fn shortcut_id(self) -> crate::ShortcutId {
        match self {
            Self::Blackhole => crate::ShortcutId::SidebarBlackhole,
            Self::Clipboard => crate::ShortcutId::SidebarClipboard,
            Self::StickyNote => crate::ShortcutId::SidebarStickyNote,
            Self::FileLock => crate::ShortcutId::SidebarFileLock,
            Self::StickerBoard => crate::ShortcutId::SidebarStickerBoard,
        }
    }

    /// Returns `true` when this tab's backing feature module is enabled.
    pub const fn is_enabled(self, features: &FeatureToggles) -> bool {
        features.is_enabled(self.feature_id())
    }

    /// Returns `self` when enabled, otherwise falls back to the first enabled sidebar tab.
    pub fn resolve_available(self, features: &FeatureToggles) -> Option<Self> {
        if self.is_enabled(features) {
            return Some(self);
        }
        Self::ALL.into_iter().find(|tab| tab.is_enabled(features))
    }
}

/// Feature module switches persisted under `[features]` in `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureToggles {
    #[serde(default = "default_true")]
    media_lyrics: bool,
    #[serde(default = "default_true")]
    blackhole: bool,
    #[serde(default = "default_true")]
    clipboard: bool,
    #[serde(default = "default_true")]
    launcher: bool,
    #[serde(default = "default_true")]
    pin_window: bool,
    #[serde(default = "default_true")]
    pet: bool,
    #[serde(default = "default_true")]
    agent_status: bool,
    #[serde(default = "default_true")]
    sticky_note: bool,
    #[serde(default = "default_true")]
    file_lock: bool,
    #[serde(default = "default_true")]
    sticker_board: bool,
    #[serde(
        default = "default_clipboard_max_items",
        deserialize_with = "deserialize_clipboard_max_items"
    )]
    clipboard_max_items: usize,
    #[serde(
        default = "default_clipboard_image_cache_mb",
        deserialize_with = "deserialize_clipboard_image_cache_mb"
    )]
    clipboard_image_cache_mb: u64,
}

impl Default for FeatureToggles {
    fn default() -> Self {
        Self::new()
    }
}

impl FeatureToggles {
    /// Creates a [`FeatureToggles`] instance with every feature enabled.
    pub const fn new() -> Self {
        Self {
            media_lyrics: true,
            blackhole: true,
            clipboard: true,
            launcher: true,
            pin_window: true,
            pet: true,
            agent_status: true,
            sticky_note: true,
            file_lock: true,
            sticker_board: true,
            clipboard_max_items: CLIPBOARD_DEFAULT_ITEMS,
            clipboard_image_cache_mb: CLIPBOARD_DEFAULT_IMAGE_CACHE_MB,
        }
    }

    /// Returns whether live SMTC media and lyric display are enabled.
    pub const fn media_lyrics(&self) -> bool {
        self.media_lyrics
    }

    /// Returns whether File Blackhole drag-drop ingestion and badge display are enabled.
    pub const fn blackhole(&self) -> bool {
        self.blackhole
    }

    /// Returns whether Semantic Clipboard capture and sidebar history are enabled.
    pub const fn clipboard(&self) -> bool {
        self.clipboard
    }

    /// Returns whether the central Quick Launcher (`Alt+Space`) is enabled.
    pub const fn launcher(&self) -> bool {
        self.launcher
    }

    /// Returns whether Always-on-Top window pinning (`Win+Ctrl+T`) is enabled.
    pub const fn pin_window(&self) -> bool {
        self.pin_window
    }

    /// Returns whether the modular desktop pet is enabled.
    pub const fn pet(&self) -> bool {
        self.pet
    }

    /// Returns whether local Agent status monitoring is enabled.
    pub const fn agent_status(&self) -> bool {
        self.agent_status
    }

    /// Returns whether Sticky Note (`贴一贴`) sidebar management and notch display are enabled.
    pub const fn sticky_note(&self) -> bool {
        self.sticky_note
    }

    /// Returns whether File Lock Detective (`锁死侦探`) sidebar tab is enabled.
    pub const fn file_lock(&self) -> bool {
        self.file_lock
    }

    /// Returns whether Sticker Board (`贴图板`) sidebar tab and floating reference windows are enabled.
    pub const fn sticker_board(&self) -> bool {
        self.sticker_board
    }

    /// Returns whether the given [`FeatureId`] is currently enabled.
    pub const fn is_enabled(&self, feature: FeatureId) -> bool {
        match feature {
            FeatureId::MediaLyrics => self.media_lyrics,
            FeatureId::Blackhole => self.blackhole,
            FeatureId::Clipboard => self.clipboard,
            FeatureId::Launcher => self.launcher,
            FeatureId::PinWindow => self.pin_window,
            FeatureId::Pet => self.pet,
            FeatureId::AgentStatus => self.agent_status,
            FeatureId::StickyNote => self.sticky_note,
            FeatureId::FileLock => self.file_lock,
            FeatureId::StickerBoard => self.sticker_board,
        }
    }

    /// Updates a feature toggle in place, returning `true` when the value changed.
    pub fn set_enabled(&mut self, feature: FeatureId, enabled: bool) -> bool {
        let slot = match feature {
            FeatureId::MediaLyrics => &mut self.media_lyrics,
            FeatureId::Blackhole => &mut self.blackhole,
            FeatureId::Clipboard => &mut self.clipboard,
            FeatureId::Launcher => &mut self.launcher,
            FeatureId::PinWindow => &mut self.pin_window,
            FeatureId::Pet => &mut self.pet,
            FeatureId::AgentStatus => &mut self.agent_status,
            FeatureId::StickyNote => &mut self.sticky_note,
            FeatureId::FileLock => &mut self.file_lock,
            FeatureId::StickerBoard => &mut self.sticker_board,
        };
        if *slot == enabled {
            return false;
        }
        *slot = enabled;
        true
    }

    /// Returns a copy with the given feature toggle replaced.
    pub fn with_enabled(mut self, feature: FeatureId, enabled: bool) -> Self {
        self.set_enabled(feature, enabled);
        self
    }

    /// Returns `true` when at least one sidebar-hosted feature is enabled.
    pub const fn has_any_sidebar_feature(&self) -> bool {
        self.blackhole || self.clipboard || self.sticky_note || self.file_lock || self.sticker_board
    }

    /// Returns the configured clipboard history entry limit (`1..=500`).
    pub const fn clipboard_max_items(&self) -> usize {
        self.clipboard_max_items
    }

    /// Updates the clipboard history entry limit, clamping to `1..=500`.
    /// Returns `true` if the effective value changed.
    pub fn set_clipboard_max_items(&mut self, value: usize) -> bool {
        let clamped = value.clamp(CLIPBOARD_MIN_ITEMS, CLIPBOARD_MAX_ITEMS);
        if self.clipboard_max_items == clamped {
            return false;
        }
        self.clipboard_max_items = clamped;
        true
    }

    /// Returns the configured clipboard image cache budget in MiB (`1..=200`).
    pub const fn clipboard_image_cache_mb(&self) -> u64 {
        self.clipboard_image_cache_mb
    }

    /// Updates the clipboard image cache budget in MiB, clamping to `1..=200`.
    /// Returns `true` if the effective value changed.
    pub fn set_clipboard_image_cache_mb(&mut self, value: u64) -> bool {
        let clamped = value.clamp(CLIPBOARD_MIN_IMAGE_CACHE_MB, CLIPBOARD_MAX_IMAGE_CACHE_MB);
        if self.clipboard_image_cache_mb == clamped {
            return false;
        }
        self.clipboard_image_cache_mb = clamped;
        true
    }
}
