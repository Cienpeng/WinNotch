use serde::{Deserialize, Serialize};

use super::FeatureToggles;

/// Default global shortcut for toggling the central launcher panel.
pub const DEFAULT_LAUNCHER_SHORTCUT: &str = "Alt+Space";

/// Default global shortcut for toggling the right sidebar drawer.
pub const DEFAULT_SIDEBAR_SHORTCUT: &str = "Alt+\\";

/// Default global shortcut for toggling active window Always-on-Top pinning.
pub const DEFAULT_PIN_SHORTCUT: &str = "Win+Ctrl+T";

/// Default global shortcut for opening the File Blackhole sidebar tab.
pub const DEFAULT_SIDEBAR_BLACKHOLE_SHORTCUT: &str = "Alt+Shift+1";

/// Default global shortcut for opening the Semantic Clipboard sidebar tab.
pub const DEFAULT_SIDEBAR_CLIPBOARD_SHORTCUT: &str = "Alt+Shift+2";

/// Default global shortcut for opening the Sticky Note sidebar tab.
pub const DEFAULT_SIDEBAR_STICKY_NOTE_SHORTCUT: &str = "Alt+Shift+3";

/// Default global shortcut for opening the File Lock Detective sidebar tab.
pub const DEFAULT_SIDEBAR_FILE_LOCK_SHORTCUT: &str = "Alt+Shift+4";

/// Default global shortcut for opening the Sticker Board sidebar tab.
pub const DEFAULT_SIDEBAR_STICKER_BOARD_SHORTCUT: &str = "Alt+Shift+5";

/// Logical identifier for each user-configurable global shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutId {
    Launcher,
    Sidebar,
    PinWindow,
    SidebarBlackhole,
    SidebarClipboard,
    SidebarStickyNote,
    SidebarFileLock,
    SidebarStickerBoard,
}

impl ShortcutId {
    /// All configurable global shortcuts in canonical order.
    pub const ALL: [Self; 8] = [
        Self::Launcher,
        Self::Sidebar,
        Self::PinWindow,
        Self::SidebarBlackhole,
        Self::SidebarClipboard,
        Self::SidebarStickyNote,
        Self::SidebarFileLock,
        Self::SidebarStickerBoard,
    ];

    /// Total number of configurable global shortcuts.
    pub const COUNT: usize = Self::ALL.len();

    /// Top-level window/action global shortcuts.
    pub const GLOBAL_ACTIONS: [Self; 3] = [Self::Launcher, Self::Sidebar, Self::PinWindow];

    /// Direct-open shortcuts for each sidebar feature tab in rail order.
    pub const SIDEBAR_TABS: [Self; 5] = [
        Self::SidebarBlackhole,
        Self::SidebarClipboard,
        Self::SidebarStickyNote,
        Self::SidebarFileLock,
        Self::SidebarStickerBoard,
    ];

    /// Stable ASCII identifier key for UI element IDs and diagnostics.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Launcher => "launcher",
            Self::Sidebar => "sidebar",
            Self::PinWindow => "pin_window",
            Self::SidebarBlackhole => "sidebar_blackhole",
            Self::SidebarClipboard => "sidebar_clipboard",
            Self::SidebarStickyNote => "sidebar_sticky_note",
            Self::SidebarFileLock => "sidebar_file_lock",
            Self::SidebarStickerBoard => "sidebar_sticker_board",
        }
    }

    /// Returns the concise Chinese label used in UI and conflict error messages.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Launcher => "中央快捷搜索",
            Self::Sidebar => "切换右侧边栏",
            Self::PinWindow => "窗口一键置顶",
            Self::SidebarBlackhole => "打开文件黑洞",
            Self::SidebarClipboard => "打开语义剪贴板",
            Self::SidebarStickyNote => "打开贴一贴",
            Self::SidebarFileLock => "打开锁死侦探",
            Self::SidebarStickerBoard => "打开贴图板",
        }
    }

    /// Returns the factory default canonical shortcut string.
    pub const fn default_shortcut(self) -> &'static str {
        match self {
            Self::Launcher => DEFAULT_LAUNCHER_SHORTCUT,
            Self::Sidebar => DEFAULT_SIDEBAR_SHORTCUT,
            Self::PinWindow => DEFAULT_PIN_SHORTCUT,
            Self::SidebarBlackhole => DEFAULT_SIDEBAR_BLACKHOLE_SHORTCUT,
            Self::SidebarClipboard => DEFAULT_SIDEBAR_CLIPBOARD_SHORTCUT,
            Self::SidebarStickyNote => DEFAULT_SIDEBAR_STICKY_NOTE_SHORTCUT,
            Self::SidebarFileLock => DEFAULT_SIDEBAR_FILE_LOCK_SHORTCUT,
            Self::SidebarStickerBoard => DEFAULT_SIDEBAR_STICKER_BOARD_SHORTCUT,
        }
    }

    /// Returns whether this global shortcut should be active under `features`.
    pub const fn is_enabled_under(self, features: &FeatureToggles) -> bool {
        match self {
            Self::Launcher => features.launcher(),
            Self::Sidebar => features.has_any_sidebar_feature(),
            Self::PinWindow => features.pin_window(),
            Self::SidebarBlackhole => features.blackhole(),
            Self::SidebarClipboard => features.clipboard(),
            Self::SidebarStickyNote => features.sticky_note(),
            Self::SidebarFileLock => features.file_lock(),
            Self::SidebarStickerBoard => features.sticker_board(),
        }
    }
}

/// Parsed, normalized representation of a global keyboard shortcut.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ParsedShortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: String,
}

impl ParsedShortcut {
    /// Parses and validates a shortcut string such as `"Alt+Space"` or `"Ctrl + Shift + K"`.
    ///
    /// Requires at least one modifier (`Ctrl` / `Alt` / `Shift` / `Win`) and exactly one valid
    /// non-modifier main key (letters, digits, `F1`–`F12`, `Space`, navigation, or common symbols).
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("快捷键不能为空".to_owned());
        }

        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut win = false;
        let mut main_key: Option<String> = None;

        for token in trimmed.split('+') {
            let part = token.trim();
            if part.is_empty() {
                return Err(format!("无效的快捷键格式：{raw}"));
            }
            let lower = part.to_ascii_lowercase();
            match lower.as_str() {
                "ctrl" | "control" => ctrl = true,
                "alt" | "option" => alt = true,
                "shift" => shift = true,
                "win" | "meta" | "super" | "cmd" | "command" | "platform" => win = true,
                "capslock" | "numlock" | "scrolllock" => {
                    return Err("不支持锁定键作为全局快捷键".to_owned());
                }
                "esc" | "escape" => {
                    return Err("Esc 保留用于取消操作，不能设为全局快捷键".to_owned());
                }
                _ => {
                    if main_key.is_some() {
                        return Err("每个快捷键只能包含一个主键".to_owned());
                    }
                    let normalized = normalize_main_key(part)?;
                    main_key = Some(normalized);
                }
            }
        }

        if !(ctrl || alt || shift || win) {
            return Err("请至少组合一个修饰键（Ctrl / Alt / Shift / Win）".to_owned());
        }
        let Some(key) = main_key else {
            return Err("请再按下一个有效主键".to_owned());
        };
        Ok(Self {
            ctrl,
            alt,
            shift,
            win,
            key,
        })
    }

    /// Formats the shortcut in canonical storage form (e.g. `"Alt+Space"`, `"Ctrl+Shift+K"`).
    pub fn to_canonical_string(&self) -> String {
        self.join_parts("+")
    }

    /// Formats the shortcut in spaced UI display form (e.g. `"Alt + Space"`, `"Win + Ctrl + T"`).
    pub fn to_display_string(&self) -> String {
        self.join_parts(" + ")
    }

    fn join_parts(&self, sep: &str) -> String {
        let mut parts = Vec::with_capacity(5);
        if self.win {
            parts.push("Win");
        }
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        parts.push(self.key.as_str());
        parts.join(sep)
    }
}

fn normalize_main_key(raw: &str) -> Result<String, String> {
    if raw.len() == 1 {
        let ch = raw.chars().next().unwrap_or(' ');
        if ch.is_ascii_alphabetic() {
            return Ok(ch.to_ascii_uppercase().to_string());
        }
        if ch.is_ascii_digit() {
            return Ok(ch.to_string());
        }
        if matches!(
            ch,
            '\\' | '/' | '-' | '=' | '[' | ']' | ';' | '\'' | ',' | '.' | '`'
        ) {
            return Ok(ch.to_string());
        }
    }

    let lower = raw.to_ascii_lowercase();
    if let Some(num_str) = lower.strip_prefix('f')
        && let Ok(num) = num_str.parse::<u8>()
        && (1..=12).contains(&num)
    {
        return Ok(format!("F{num}"));
    }

    let named = match lower.as_str() {
        "space" | "spacebar" => "Space",
        "tab" => "Tab",
        "enter" | "return" => "Enter",
        "backspace" => "Backspace",
        "delete" | "del" => "Delete",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "page_up" | "pgup" => "PageUp",
        "pagedown" | "page_down" | "pgdn" => "PageDown",
        "up" | "arrowup" => "Up",
        "down" | "arrowdown" => "Down",
        "left" | "arrowleft" => "Left",
        "right" | "arrowright" => "Right",
        "backslash" | "oem_5" => "\\",
        _ => return Err(format!("不支持的按键：{raw}")),
    };
    Ok(named.to_owned())
}

fn default_launcher_shortcut() -> String {
    DEFAULT_LAUNCHER_SHORTCUT.to_owned()
}

fn default_sidebar_shortcut() -> String {
    DEFAULT_SIDEBAR_SHORTCUT.to_owned()
}

fn default_pin_shortcut() -> String {
    DEFAULT_PIN_SHORTCUT.to_owned()
}

fn default_sidebar_blackhole_shortcut() -> String {
    DEFAULT_SIDEBAR_BLACKHOLE_SHORTCUT.to_owned()
}

fn default_sidebar_clipboard_shortcut() -> String {
    DEFAULT_SIDEBAR_CLIPBOARD_SHORTCUT.to_owned()
}

fn default_sidebar_sticky_note_shortcut() -> String {
    DEFAULT_SIDEBAR_STICKY_NOTE_SHORTCUT.to_owned()
}

fn default_sidebar_file_lock_shortcut() -> String {
    DEFAULT_SIDEBAR_FILE_LOCK_SHORTCUT.to_owned()
}

fn default_sidebar_sticker_board_shortcut() -> String {
    DEFAULT_SIDEBAR_STICKER_BOARD_SHORTCUT.to_owned()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct ShortcutsData {
    #[serde(default = "default_launcher_shortcut")]
    launcher: String,
    #[serde(default = "default_sidebar_shortcut")]
    sidebar: String,
    #[serde(default = "default_pin_shortcut")]
    pin_window: String,
    #[serde(default = "default_sidebar_blackhole_shortcut")]
    sidebar_blackhole: String,
    #[serde(default = "default_sidebar_clipboard_shortcut")]
    sidebar_clipboard: String,
    #[serde(default = "default_sidebar_sticky_note_shortcut")]
    sidebar_sticky_note: String,
    #[serde(default = "default_sidebar_file_lock_shortcut")]
    sidebar_file_lock: String,
    #[serde(default = "default_sidebar_sticker_board_shortcut")]
    sidebar_sticker_board: String,
}

impl Default for ShortcutsData {
    fn default() -> Self {
        Self {
            launcher: default_launcher_shortcut(),
            sidebar: default_sidebar_shortcut(),
            pin_window: default_pin_shortcut(),
            sidebar_blackhole: default_sidebar_blackhole_shortcut(),
            sidebar_clipboard: default_sidebar_clipboard_shortcut(),
            sidebar_sticky_note: default_sidebar_sticky_note_shortcut(),
            sidebar_file_lock: default_sidebar_file_lock_shortcut(),
            sidebar_sticker_board: default_sidebar_sticker_board_shortcut(),
        }
    }
}

/// Persistent global keyboard shortcut configuration (`[shortcuts]` in `config.toml`).
///
/// Boxed transparently so `AppConfig`, `StateEvent`, and `AppCommand` enums stay compact.
/// Every entry is guaranteed to resolve to a valid non-empty canonical shortcut;
/// invalid or missing entries in older config files fall back gracefully to factory defaults.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ShortcutsConfig(Box<ShortcutsData>);

impl ShortcutsConfig {
    /// Returns the raw configured launcher shortcut string (falls back to default if invalid).
    pub fn launcher(&self) -> &str {
        self.effective_str(ShortcutId::Launcher)
    }

    /// Returns the raw configured sidebar shortcut string (falls back to default if invalid).
    pub fn sidebar(&self) -> &str {
        self.effective_str(ShortcutId::Sidebar)
    }

    /// Returns the raw configured pin-window shortcut string (falls back to default if invalid).
    pub fn pin_window(&self) -> &str {
        self.effective_str(ShortcutId::PinWindow)
    }

    /// Returns the raw configured File Blackhole shortcut string (falls back to default if invalid).
    pub fn sidebar_blackhole(&self) -> &str {
        self.effective_str(ShortcutId::SidebarBlackhole)
    }

    /// Returns the raw configured Semantic Clipboard shortcut string (falls back to default if invalid).
    pub fn sidebar_clipboard(&self) -> &str {
        self.effective_str(ShortcutId::SidebarClipboard)
    }

    /// Returns the raw configured Sticky Note shortcut string (falls back to default if invalid).
    pub fn sidebar_sticky_note(&self) -> &str {
        self.effective_str(ShortcutId::SidebarStickyNote)
    }

    /// Returns the raw configured File Lock Detective shortcut string (falls back to default if invalid).
    pub fn sidebar_file_lock(&self) -> &str {
        self.effective_str(ShortcutId::SidebarFileLock)
    }

    /// Returns the raw configured Sticker Board shortcut string (falls back to default if invalid).
    pub fn sidebar_sticker_board(&self) -> &str {
        self.effective_str(ShortcutId::SidebarStickerBoard)
    }

    /// Returns `true` when `id` has a non-empty shortcut binding configured.
    pub fn is_set(&self, id: ShortcutId) -> bool {
        !self.raw_field(id).trim().is_empty()
    }

    /// Returns the validated canonical string for `id`, empty string when disabled,
    /// or factory default if a non-empty entry on disk is corrupted.
    pub fn get(&self, id: ShortcutId) -> &str {
        self.effective_str(id)
    }

    /// Returns the parsed shortcut for `id`, `None` when disabled, or factory default if corrupted.
    pub fn parsed(&self, id: ShortcutId) -> Option<ParsedShortcut> {
        let raw = self.raw_field(id).trim();
        if raw.is_empty() {
            return None;
        }
        ParsedShortcut::parse(raw)
            .or_else(|_| ParsedShortcut::parse(id.default_shortcut()))
            .ok()
    }

    /// Returns the spaced UI display string for `id` when enabled, or `None` when disabled.
    pub fn display_opt(&self, id: ShortcutId) -> Option<String> {
        self.parsed(id).map(|parsed| parsed.to_display_string())
    }

    /// Returns the spaced UI display string for `id` (e.g. `"Alt + Space"`), or `"未设置"` when disabled.
    pub fn display(&self, id: ShortcutId) -> String {
        self.display_opt(id).unwrap_or_else(|| "未设置".to_owned())
    }

    /// Validates and updates the shortcut for `id`, returning `true` if the canonical value changed.
    pub fn set(&mut self, id: ShortcutId, raw: &str) -> Result<bool, String> {
        let canonical = ParsedShortcut::parse(raw)?.to_canonical_string();
        let slot = self.raw_field_mut(id);
        if *slot == canonical {
            return Ok(false);
        }
        *slot = canonical;
        Ok(true)
    }

    /// Clears (disables) the shortcut for `id`, returning `true` if a binding was removed.
    pub fn clear(&mut self, id: ShortcutId) -> bool {
        let slot = self.raw_field_mut(id);
        if slot.is_empty() {
            return false;
        }
        slot.clear();
        true
    }

    /// Returns another [`ShortcutId`] already bound to `candidate`, if any.
    pub fn find_duplicate(
        &self,
        target: ShortcutId,
        candidate: &ParsedShortcut,
    ) -> Option<ShortcutId> {
        ShortcutId::ALL
            .into_iter()
            .filter(|id| *id != target)
            .find(|id| self.parsed(*id).as_ref() == Some(candidate))
    }

    fn raw_field(&self, id: ShortcutId) -> &str {
        match id {
            ShortcutId::Launcher => &self.0.launcher,
            ShortcutId::Sidebar => &self.0.sidebar,
            ShortcutId::PinWindow => &self.0.pin_window,
            ShortcutId::SidebarBlackhole => &self.0.sidebar_blackhole,
            ShortcutId::SidebarClipboard => &self.0.sidebar_clipboard,
            ShortcutId::SidebarStickyNote => &self.0.sidebar_sticky_note,
            ShortcutId::SidebarFileLock => &self.0.sidebar_file_lock,
            ShortcutId::SidebarStickerBoard => &self.0.sidebar_sticker_board,
        }
    }

    fn raw_field_mut(&mut self, id: ShortcutId) -> &mut String {
        match id {
            ShortcutId::Launcher => &mut self.0.launcher,
            ShortcutId::Sidebar => &mut self.0.sidebar,
            ShortcutId::PinWindow => &mut self.0.pin_window,
            ShortcutId::SidebarBlackhole => &mut self.0.sidebar_blackhole,
            ShortcutId::SidebarClipboard => &mut self.0.sidebar_clipboard,
            ShortcutId::SidebarStickyNote => &mut self.0.sidebar_sticky_note,
            ShortcutId::SidebarFileLock => &mut self.0.sidebar_file_lock,
            ShortcutId::SidebarStickerBoard => &mut self.0.sidebar_sticker_board,
        }
    }

    fn effective_str(&self, id: ShortcutId) -> &str {
        let raw = self.raw_field(id);
        if raw.trim().is_empty() {
            return "";
        }
        if ParsedShortcut::parse(raw).is_ok() {
            raw
        } else {
            id.default_shortcut()
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/core_state/config/shortcuts_tests.rs"]
mod tests;
