use serde::{Deserialize, Serialize};

/// Default global shortcut for toggling the central launcher panel.
pub const DEFAULT_LAUNCHER_SHORTCUT: &str = "Alt+Space";

/// Default global shortcut for toggling the right sidebar drawer.
pub const DEFAULT_SIDEBAR_SHORTCUT: &str = "Alt+\\";

/// Default global shortcut for toggling active window Always-on-Top pinning.
pub const DEFAULT_PIN_SHORTCUT: &str = "Win+Ctrl+T";

/// Logical identifier for each user-configurable global shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutId {
    Launcher,
    Sidebar,
    PinWindow,
}

impl ShortcutId {
    /// All configurable global shortcuts in Settings display order.
    pub const ALL: [Self; 3] = [Self::Launcher, Self::Sidebar, Self::PinWindow];

    /// Returns the concise Chinese label used in UI and conflict error messages.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Launcher => "中央快捷搜索",
            Self::Sidebar => "切换右侧边栏",
            Self::PinWindow => "窗口一键置顶",
        }
    }

    /// Returns the factory default canonical shortcut string.
    pub const fn default_shortcut(self) -> &'static str {
        match self {
            Self::Launcher => DEFAULT_LAUNCHER_SHORTCUT,
            Self::Sidebar => DEFAULT_SIDEBAR_SHORTCUT,
            Self::PinWindow => DEFAULT_PIN_SHORTCUT,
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

/// Persistent global keyboard shortcut configuration (`[shortcuts]` in `config.toml`).
///
/// Every entry is guaranteed to resolve to a valid non-empty canonical shortcut;
/// invalid or missing entries in older config files fall back gracefully to factory defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutsConfig {
    #[serde(default = "default_launcher_shortcut")]
    launcher: String,
    #[serde(default = "default_sidebar_shortcut")]
    sidebar: String,
    #[serde(default = "default_pin_shortcut")]
    pin_window: String,
}

impl Default for ShortcutsConfig {
    fn default() -> Self {
        Self {
            launcher: default_launcher_shortcut(),
            sidebar: default_sidebar_shortcut(),
            pin_window: default_pin_shortcut(),
        }
    }
}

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

    /// Returns the validated canonical string for `id`, falling back to factory default.
    pub fn get(&self, id: ShortcutId) -> &str {
        self.effective_str(id)
    }

    /// Returns the parsed shortcut for `id`, falling back to factory default if corrupted on disk.
    pub fn parsed(&self, id: ShortcutId) -> ParsedShortcut {
        let raw = self.raw_field(id);
        ParsedShortcut::parse(raw)
            .or_else(|_| ParsedShortcut::parse(id.default_shortcut()))
            .unwrap_or_else(|_| ParsedShortcut {
                ctrl: false,
                alt: true,
                shift: false,
                win: false,
                key: "Space".to_owned(),
            })
    }

    /// Returns the spaced UI display string for `id` (e.g. `"Alt + Space"`).
    pub fn display(&self, id: ShortcutId) -> String {
        self.parsed(id).to_display_string()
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

    /// Returns another [`ShortcutId`] already bound to `candidate`, if any.
    pub fn find_duplicate(
        &self,
        target: ShortcutId,
        candidate: &ParsedShortcut,
    ) -> Option<ShortcutId> {
        ShortcutId::ALL
            .into_iter()
            .filter(|id| *id != target)
            .find(|id| self.parsed(*id) == *candidate)
    }

    fn raw_field(&self, id: ShortcutId) -> &str {
        match id {
            ShortcutId::Launcher => &self.launcher,
            ShortcutId::Sidebar => &self.sidebar,
            ShortcutId::PinWindow => &self.pin_window,
        }
    }

    fn raw_field_mut(&mut self, id: ShortcutId) -> &mut String {
        match id {
            ShortcutId::Launcher => &mut self.launcher,
            ShortcutId::Sidebar => &mut self.sidebar,
            ShortcutId::PinWindow => &mut self.pin_window,
        }
    }

    fn effective_str(&self, id: ShortcutId) -> &str {
        let raw = self.raw_field(id);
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
