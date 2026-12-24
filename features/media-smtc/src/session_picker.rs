const BROWSER_APP_PATTERNS: &[&str] = &[
    "chrome",
    "msedge",
    "edge",
    "firefox",
    "brave",
    "opera",
    "vivaldi",
    "arc.exe",
    "360se",
    "360chrome",
    "qqbrowser",
    "sogouexplorer",
    "quark",
    "ucbrowser",
    "yandex",
    "chromium",
    "waterfox",
    "librewolf",
    "zen.exe",
];

const DEDICATED_MUSIC_PATTERNS: &[&str] = &[
    "qqmusic",
    "cloudmusic",
    "spotify",
    "kugou",
    "kuwo",
    "applemusic",
    "appleinc.applemusic",
    "itunes",
    "foobar2000",
    "aimp",
    "musicbee",
    "tidal",
    "deezer",
    "qobuz",
    "lx-music",
    "yesplaymusic",
    "alger",
    "saltplayer",
    "dopamine",
    "cider",
    "listen1",
    "migu",
    "qishui",
    "music.ui",
    "zune",
];

const FRIENDLY_NAMES: &[(&str, &str)] = &[
    ("qqmusic", "QQ音乐"),
    ("cloudmusic", "网易云音乐"),
    ("spotify", "Spotify"),
    ("kugou", "酷狗音乐"),
    ("kuwo", "酷我音乐"),
    ("applemusic", "Apple Music"),
    ("appleinc.applemusic", "Apple Music"),
    ("itunes", "iTunes"),
    ("foobar2000", "foobar2000"),
    ("aimp", "AIMP"),
    ("musicbee", "MusicBee"),
    ("tidal", "TIDAL"),
    ("deezer", "Deezer"),
    ("qobuz", "Qobuz"),
    ("lx-music", "洛雪音乐"),
    ("yesplaymusic", "YesPlayMusic"),
    ("qishui", "汽水音乐"),
    ("saltplayer", "Salt Player"),
    ("potplayer", "PotPlayer"),
    ("vlc", "VLC"),
    ("music.ui", "媒体播放器"),
    ("zune", "媒体播放器"),
    ("msedge", "Edge"),
    ("edge", "Edge"),
    ("chrome", "Chrome"),
    ("firefox", "Firefox"),
];

/// Configuration governing SMTC multi-session filtering and player prioritization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionFilterConfig {
    ignore_browser_sessions: bool,
    ignored_app_patterns: Vec<String>,
    preferred_app_patterns: Vec<String>,
}

impl Default for SessionFilterConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionFilterConfig {
    /// Creates the default filter config that ignores browser tabs and prioritizes music apps.
    pub fn new() -> Self {
        Self {
            ignore_browser_sessions: true,
            ignored_app_patterns: Vec::new(),
            preferred_app_patterns: Vec::new(),
        }
    }

    /// Sets whether browser SMTC sessions should be filtered out.
    pub fn with_ignore_browser_sessions(mut self, ignore: bool) -> Self {
        self.ignore_browser_sessions = ignore;
        self
    }

    /// Appends a case-insensitive substring pattern of AUMIDs to ignore.
    pub fn with_ignored_pattern(mut self, pattern: impl Into<String>) -> Self {
        let normalized = pattern.into().trim().to_ascii_lowercase();
        if !normalized.is_empty() {
            self.ignored_app_patterns.push(normalized);
        }
        self
    }

    /// Appends a case-insensitive substring pattern of AUMIDs to prefer.
    pub fn with_preferred_pattern(mut self, pattern: impl Into<String>) -> Self {
        let normalized = pattern.into().trim().to_ascii_lowercase();
        if !normalized.is_empty() {
            self.preferred_app_patterns.push(normalized);
        }
        self
    }

    /// Returns whether browser SMTC sessions are ignored.
    pub fn ignore_browser_sessions(&self) -> bool {
        self.ignore_browser_sessions
    }
}

/// Snapshot of an enumerated SMTC session used for deterministic selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionCandidate {
    index: usize,
    source_app_id: String,
    is_system_current: bool,
    is_playing: bool,
    is_closed: bool,
}

impl SessionCandidate {
    /// Creates a candidate descriptor for session `index` and `source_app_id`.
    pub fn new(index: usize, source_app_id: impl Into<String>) -> Self {
        Self {
            index,
            source_app_id: source_app_id.into(),
            is_system_current: false,
            is_playing: false,
            is_closed: false,
        }
    }

    /// Marks whether Windows considers this the current system session.
    pub fn with_system_current(mut self, is_current: bool) -> Self {
        self.is_system_current = is_current;
        self
    }

    /// Marks whether this session is actively playing.
    pub fn with_playing(mut self, is_playing: bool) -> Self {
        self.is_playing = is_playing;
        self
    }

    /// Marks whether this session has reported `PlaybackStatus::Closed`.
    pub fn with_closed(mut self, is_closed: bool) -> Self {
        self.is_closed = is_closed;
        self
    }

    /// Returns the original index in the SMTC session list.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Returns the raw `SourceAppUserModelId`.
    pub fn source_app_id(&self) -> &str {
        &self.source_app_id
    }
}

/// Returns `true` if `source_app_id` belongs to a known web browser.
pub fn is_browser_app(source_app_id: &str) -> bool {
    let lower = source_app_id.to_ascii_lowercase();
    BROWSER_APP_PATTERNS.iter().any(|p| lower.contains(p))
}

/// Returns `true` if `source_app_id` belongs to a known standalone music client.
pub fn is_dedicated_music_app(source_app_id: &str) -> bool {
    let lower = source_app_id.to_ascii_lowercase();
    DEDICATED_MUSIC_PATTERNS.iter().any(|p| lower.contains(p))
}

/// Selects the highest-priority eligible SMTC session index from `candidates`.
pub fn pick_best_session(
    candidates: &[SessionCandidate],
    filter: &SessionFilterConfig,
    previously_bound_app_id: Option<&str>,
) -> Option<usize> {
    let mut best: Option<(i32, usize)> = None;

    for candidate in candidates {
        if candidate.is_closed {
            continue;
        }
        let lower = candidate.source_app_id.to_ascii_lowercase();
        let browser = is_browser_app(&lower);
        if filter.ignore_browser_sessions && browser {
            continue;
        }
        if filter
            .ignored_app_patterns
            .iter()
            .any(|pat| lower.contains(pat.as_str()))
        {
            continue;
        }

        let is_preferred = is_dedicated_music_app(&lower)
            || filter
                .preferred_app_patterns
                .iter()
                .any(|pat| lower.contains(pat.as_str()));

        let tier_score = if is_preferred {
            200
        } else if !browser {
            100
        } else {
            0
        };

        let mut score = tier_score;
        if candidate.is_playing {
            score += 40;
        }
        if candidate.is_system_current {
            score += 10;
        }
        if previously_bound_app_id == Some(candidate.source_app_id.as_str()) {
            score += 5;
        }

        let replace = match best {
            None => true,
            Some((best_score, best_idx)) => {
                score > best_score || (score == best_score && candidate.index < best_idx)
            }
        };
        if replace {
            best = Some((score, candidate.index));
        }
    }

    best.map(|(_, idx)| idx)
}

/// Maps a raw SMTC `SourceAppUserModelId` to a concise human-readable player name.
pub fn friendly_app_name(source_app_id: &str) -> String {
    let trimmed = source_app_id.trim();
    if trimmed.is_empty() {
        return "媒体会话".to_owned();
    }
    let lower = trimmed.to_ascii_lowercase();
    for (pattern, label) in FRIENDLY_NAMES {
        if lower.contains(pattern) {
            return (*label).to_owned();
        }
    }

    let tail = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    let no_bang = tail.split('!').next().unwrap_or(tail);
    let no_pkg_suffix = no_bang.split('_').next().unwrap_or(no_bang);
    let cleaned = if no_pkg_suffix.to_ascii_lowercase().ends_with(".exe") && no_pkg_suffix.len() > 4
    {
        &no_pkg_suffix[..no_pkg_suffix.len() - 4]
    } else {
        no_pkg_suffix
    };

    if cleaned.trim().is_empty() {
        "媒体会话".to_owned()
    } else {
        cleaned.trim().to_owned()
    }
}

#[cfg(test)]
#[path = "../../../tests/media_smtc/session_picker_tests.rs"]
mod tests;
