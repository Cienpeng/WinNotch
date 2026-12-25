use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Broad file classification used to pick icons and badges in the sidebar UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileCategory {
    Folder,
    Image,
    Document,
    Archive,
    Code,
    Other,
}

impl FileCategory {
    /// Classifies an entry strictly from `is_dir` and lowercased file extension.
    pub fn from_metadata(is_dir: bool, ext: Option<&str>) -> Self {
        if is_dir {
            return Self::Folder;
        }
        match ext.map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "svg") => Self::Image,
            Some(
                "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "rtf"
                | "csv" | "epub",
            ) => Self::Document,
            Some("zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst") => Self::Archive,
            Some(
                "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "java" | "c" | "cpp" | "h"
                | "hpp" | "cs" | "json" | "toml" | "yaml" | "yml" | "xml" | "html" | "css" | "sql"
                | "sh" | "ps1" | "bat",
            ) => Self::Code,
            _ => Self::Other,
        }
    }

    /// Returns a concise Chinese label for the file category.
    pub fn label(self) -> &'static str {
        match self {
            Self::Folder => "文件夹",
            Self::Image => "图片",
            Self::Document => "文档",
            Self::Archive => "压缩包",
            Self::Code => "代码",
            Self::Other => "文件",
        }
    }
}

/// Metadata record for a zero-copy file or directory stashed in the File Blackhole.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashedFile {
    pub id: i64,
    pub path: PathBuf,
    pub name: String,
    pub tag: Option<String>,
    pub size_bytes: u64,
    pub is_dir: bool,
    pub ext: Option<String>,
    pub added_at_ms: i64,
    pub exists: bool,
}

impl StashedFile {
    /// Returns the custom `tag` when present and non-empty, otherwise the original file name.
    pub fn display_name(&self) -> &str {
        self.tag
            .as_deref()
            .filter(|t| !t.is_empty())
            .unwrap_or(&self.name)
    }

    /// Returns the UI category derived from directory flag and extension.
    pub fn category(&self) -> FileCategory {
        FileCategory::from_metadata(self.is_dir, self.ext.as_deref())
    }

    /// Returns `true` when the entry exists on disk and uses a thumbnail-previewable image format.
    pub fn is_previewable_image(&self) -> bool {
        self.exists
            && !self.is_dir
            && matches!(
                self.ext.as_deref(),
                Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp")
            )
    }

    /// Returns a human-readable file size or `"文件夹"` for directories.
    pub fn formatted_size(&self) -> String {
        if self.is_dir {
            "文件夹".to_owned()
        } else {
            format_file_size(self.size_bytes)
        }
    }

    /// Returns a concise relative timestamp compared to the current wall clock.
    pub fn formatted_added_time(&self) -> String {
        format_relative_time(self.added_at_ms, current_time_ms())
    }
}

/// Formats a byte count into a compact human-readable string (`B / KB / MB / GB`).
pub fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

/// Formats `added_at_ms` relative to `now_ms` in concise Chinese (`刚刚 / N 分钟前 / N 小时前 / N 天前`).
pub fn format_relative_time(added_at_ms: i64, now_ms: i64) -> String {
    let diff_secs = (now_ms.saturating_sub(added_at_ms) / 1000).max(0);
    if diff_secs < 60 {
        "刚刚".to_owned()
    } else if diff_secs < 3600 {
        format!("{} 分钟前", diff_secs / 60)
    } else if diff_secs < 86_400 {
        format!("{} 小时前", diff_secs / 3600)
    } else {
        format!("{} 天前", diff_secs / 86_400)
    }
}

/// Summary returned after ingesting a batch of dropped paths.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IngestSummary {
    pub total_processed: usize,
    pub inserted: usize,
    pub updated: usize,
    pub total_count: usize,
}

/// Internal probed metadata prepared for SQLite upsert without reading file contents.
pub(crate) struct ProbedFile {
    pub(crate) path_key: String,
    pub(crate) path: String,
    pub(crate) name: String,
    pub(crate) size_bytes: u64,
    pub(crate) is_dir: bool,
    pub(crate) ext: Option<String>,
}

/// Normalizes a filesystem path into a canonical deduplication key.
///
/// Strips Windows verbatim prefixes (`\\?\`, `\\?\UNC\`) and normalizes separators
/// and casing on Windows so duplicate drops match reliably.
pub fn normalize_path_key(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let raw = strip_verbatim_prefix(&resolved.to_string_lossy());
    #[cfg(windows)]
    {
        let mut norm = raw.replace('/', "\\");
        while norm.len() > 3 && norm.ends_with('\\') {
            norm.pop();
        }
        norm.to_lowercase()
    }
    #[cfg(not(windows))]
    {
        let mut norm = raw;
        while norm.len() > 1 && norm.ends_with('/') {
            norm.pop();
        }
        norm
    }
}

/// Deduplicates a slice of paths using [`normalize_path_key`] while preserving first-seen order.
pub fn deduplicate_paths(paths: &[PathBuf]) -> Vec<PathBuf> {
    deduplicate_paths_with_keys(paths)
        .into_iter()
        .map(|(p, _)| p)
        .collect()
}

/// Deduplicates paths while returning each path's precomputed canonical `path_key`
/// so callers never invoke `std::fs::canonicalize` twice per item.
pub(crate) fn deduplicate_paths_with_keys(paths: &[PathBuf]) -> Vec<(PathBuf, String)> {
    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for path in paths {
        let raw = path.to_string_lossy();
        if raw.trim().is_empty() {
            continue;
        }
        let key = normalize_path_key(path);
        if key.is_empty() {
            continue;
        }
        if seen.insert(key.clone()) {
            unique.push((path.clone(), key));
        }
    }
    unique
}

/// Probes filesystem metadata only (zero-copy; never opens or reads file bytes).
pub(crate) fn probe_file_with_key(path: &Path, path_key: String) -> Option<ProbedFile> {
    let path_str = strip_verbatim_prefix(&path.to_string_lossy());
    if path_str.trim().is_empty() || path_key.is_empty() {
        return None;
    }

    let meta = std::fs::metadata(path).or_else(|_| std::fs::symlink_metadata(path));
    let is_dir = meta.as_ref().is_ok_and(|m| m.is_dir());
    let size_bytes = if is_dir {
        0
    } else {
        meta.as_ref().map_or(0, |m| m.len())
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path_str.clone());
    let ext = if is_dir {
        None
    } else {
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .filter(|s| !s.is_empty())
    };

    Some(ProbedFile {
        path_key,
        path: path_str,
        name,
        size_bytes,
        is_dir,
        ext,
    })
}

/// Returns the current Unix epoch timestamp in milliseconds.
pub(crate) fn current_time_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn strip_verbatim_prefix(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        raw.to_owned()
    }
}

#[cfg(test)]
#[path = "../../../tests/blackhole/model_tests.rs"]
mod tests;
