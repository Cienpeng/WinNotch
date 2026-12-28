use std::path::PathBuf;

/// Category filter tabs displayed in `launcher_win`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SearchTab {
    #[default]
    All,
    Apps,
    Files,
    Clipboard,
    System,
}

impl SearchTab {
    /// Ordered list of all launcher tabs for rendering and cycling.
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Apps,
        Self::Files,
        Self::Clipboard,
        Self::System,
    ];

    /// Returns the concise Chinese label displayed in the capsule tab bar.
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Apps => "应用",
            Self::Files => "文件",
            Self::Clipboard => "剪贴板",
            Self::System => "系统",
        }
    }

    /// Cycles forward to the next tab (`Alt + →`).
    pub const fn next(self) -> Self {
        match self {
            Self::All => Self::Apps,
            Self::Apps => Self::Files,
            Self::Files => Self::Clipboard,
            Self::Clipboard => Self::System,
            Self::System => Self::All,
        }
    }

    /// Cycles backward to the previous tab (`Alt + ←`).
    pub const fn prev(self) -> Self {
        match self {
            Self::All => Self::System,
            Self::Apps => Self::All,
            Self::Files => Self::Apps,
            Self::Clipboard => Self::Files,
            Self::System => Self::Clipboard,
        }
    }
}

/// High-level source category of a [`SearchResult`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResultKind {
    App,
    File,
    Clipboard,
    System,
}

impl ResultKind {
    /// Returns the concise Chinese group heading label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::App => "应用",
            Self::File => "文件",
            Self::Clipboard => "剪贴板",
            Self::System => "系统指令",
        }
    }
}

/// Built-in system actions exposed under the `System` category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SystemCommand {
    LockScreen,
    Sleep,
    OpenSettings,
    OpenTaskManager,
    OpenTerminal,
    EmptyRecycleBin,
    RefreshAppIndex,
    UnpinAllWindows,
    OpenWinNotchSettings,
}

/// Primary executable action associated with a [`SearchResult`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionKind {
    LaunchApp(PathBuf),
    OpenFile(PathBuf),
    WriteClipboardText(String),
    WriteClipboardImage(PathBuf),
    RunSystem(SystemCommand),
}

/// Evaluated inline mathematical expression result shown as ghost text.
#[derive(Debug, Clone, PartialEq)]
pub struct CalcResult {
    expression: String,
    formatted: String,
    value: f64,
}

impl CalcResult {
    /// Creates a new [`CalcResult`].
    pub fn new(expression: String, formatted: String, value: f64) -> Self {
        Self {
            expression,
            formatted,
            value,
        }
    }

    /// Returns the original trimmed expression string.
    pub fn expression(&self) -> &str {
        &self.expression
    }

    /// Returns the formatted result string without floating-point glitches.
    pub fn formatted(&self) -> &str {
        &self.formatted
    }

    /// Returns the raw evaluated floating-point value.
    pub fn value(&self) -> f64 {
        self.value
    }
}

/// Optional category-specific metadata carried by a [`SearchResult`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResultMeta {
    pub file_size: Option<u64>,
    pub modified_unix_secs: Option<i64>,
    pub is_dir: bool,
    pub clipboard_id: Option<i64>,
    pub clipboard_kind: Option<String>,
    pub color_rgba: Option<[u8; 4]>,
    pub source_app: Option<String>,
    pub system_cmd: Option<SystemCommand>,
}

/// Unified launcher result row produced across apps, files, clipboard, and system commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    pub id: String,
    pub kind: ResultKind,
    pub action: ActionKind,
    pub title: String,
    pub subtitle: String,
    pub path: Option<PathBuf>,
    pub score: u32,
    pub meta: ResultMeta,
}

/// Indexed Start Menu application entry cached in memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub search_key: String,
    pub source_dir: String,
}
