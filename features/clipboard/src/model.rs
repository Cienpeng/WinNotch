use std::path::PathBuf;

/// Semantic category detected for a clipboard entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContentKind {
    Text,
    Code,
    Link,
    Color,
    Image,
}

impl ContentKind {
    /// Returns the persistent SQLite string identifier for this kind.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Code => "code",
            Self::Link => "link",
            Self::Color => "color",
            Self::Image => "image",
        }
    }

    /// Parses a stored SQLite string identifier into [`ContentKind`], defaulting to `Text`.
    pub fn from_db(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "code" => Self::Code,
            "link" => Self::Link,
            "color" => Self::Color,
            "image" => Self::Image,
            _ => Self::Text,
        }
    }

    /// Returns a concise Chinese display label for UI badges and filters.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Text => "文本",
            Self::Code => "代码",
            Self::Link => "链接",
            Self::Color => "颜色",
            Self::Image => "图片",
        }
    }
}

/// Persisted clipboard history entry returned to UI and search callers.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardItem {
    pub id: i64,
    pub kind: ContentKind,
    pub text_content: Option<String>,
    pub text_char_count: Option<usize>,
    pub is_text_truncated: bool,
    pub image_path: Option<PathBuf>,
    pub image_width: Option<u32>,
    pub image_height: Option<u32>,
    pub color_rgba: Option<[u8; 4]>,
    pub content_hash: String,
    pub source_app: Option<String>,
    pub pinned: bool,
    pub updated_at_ms: i64,
}

impl ClipboardItem {
    /// Returns a concise relative timestamp string compared to the current wall clock.
    pub fn formatted_updated_time(&self) -> String {
        format_relative_time(self.updated_at_ms, current_time_ms())
    }

    /// Returns total Unicode scalar characters in `text_content`, or `0` for image entries.
    pub fn char_count(&self) -> usize {
        self.text_char_count.unwrap_or_else(|| {
            self.text_content
                .as_deref()
                .map_or(0, |text| text.chars().count())
        })
    }

    /// Builds a clean multi-line preview trimmed to `max_lines` and `max_chars_per_line`
    /// without allocating a full line array over large documents.
    pub fn preview_text(&self, max_lines: usize, max_chars_per_line: usize) -> String {
        let Some(raw) = self.text_content.as_deref() else {
            return String::new();
        };
        if max_lines == 0 || max_chars_per_line == 0 {
            return String::new();
        }

        let mut collected: Vec<&str> = Vec::with_capacity(max_lines);
        let mut pending_blanks = 0usize;
        let mut has_more_lines = false;
        for line in raw.lines().skip_while(|line| line.trim().is_empty()) {
            if line.trim().is_empty() {
                pending_blanks += 1;
                continue;
            }
            while pending_blanks > 0 && collected.len() < max_lines {
                collected.push("");
                pending_blanks -= 1;
            }
            if collected.len() >= max_lines {
                has_more_lines = true;
                break;
            }
            collected.push(line);
        }
        if collected.is_empty() {
            return raw.trim().to_owned();
        }

        let mut out = String::new();
        for (idx, line) in collected.iter().enumerate() {
            if idx > 0 {
                out.push('\n');
            }
            let line = line.trim_end();
            if let Some((byte_end, _)) = line.char_indices().nth(max_chars_per_line) {
                out.push_str(&line[..byte_end]);
                out.push('…');
            } else {
                out.push_str(line);
            }
        }
        if has_more_lines || (self.is_text_truncated && collected.len() >= max_lines) {
            out.push_str("\n…");
        }
        out
    }

    /// Formats image dimensions as `W × H` when present.
    pub fn resolution_label(&self) -> Option<String> {
        match (self.image_width, self.image_height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => Some(format!("{w} × {h}")),
            _ => None,
        }
    }

    /// Formats `color_rgba` as `rgb(r, g, b)` or `rgba(r, g, b, a)`.
    pub fn color_rgba_label(&self) -> Option<String> {
        let [r, g, b, a] = self.color_rgba?;
        if a == u8::MAX {
            Some(format!("rgb({r}, {g}, {b})"))
        } else {
            let alpha = f32::from(a) / 255.0;
            Some(format!("rgba({r}, {g}, {b}, {alpha:.2})"))
        }
    }
}

/// Filter and pagination parameters for querying clipboard history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardQuery {
    pub keyword: String,
    pub kind_filter: Option<ContentKind>,
    pub pinned_only: bool,
    pub limit: usize,
}

impl Default for ClipboardQuery {
    fn default() -> Self {
        Self {
            keyword: String::new(),
            kind_filter: None,
            pinned_only: false,
            limit: 100,
        }
    }
}

impl ClipboardQuery {
    /// Creates an unfiltered query returning up to `100` recent items.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the search keyword (trimmed when executed).
    pub fn with_keyword(mut self, keyword: impl Into<String>) -> Self {
        self.keyword = keyword.into();
        self
    }

    /// Restricts results to a single [`ContentKind`].
    pub fn with_kind(mut self, kind: Option<ContentKind>) -> Self {
        self.kind_filter = kind;
        self
    }

    /// Restricts results to pinned items when `true`.
    pub fn with_pinned_only(mut self, pinned_only: bool) -> Self {
        self.pinned_only = pinned_only;
        self
    }

    /// Caps the maximum number of returned entries.
    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = limit;
        self
    }
}

/// Unclassified clipboard payload ready to be ingested by [`crate::ClipboardService`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewClipboardItem {
    Text {
        text: String,
        source_app: Option<String>,
    },
    Image {
        png_bytes: Vec<u8>,
        width: u32,
        height: u32,
        source_app: Option<String>,
    },
}

/// Formats `updated_at_ms` relative to `now_ms` in concise Chinese (`刚刚 / N 分钟前 / N 小时前 / N 天前`).
pub fn format_relative_time(updated_at_ms: i64, now_ms: i64) -> String {
    common::format_relative_time(updated_at_ms, now_ms)
}

/// Returns the current Unix epoch timestamp in milliseconds.
pub(crate) fn current_time_ms() -> i64 {
    common::current_time_ms()
}
