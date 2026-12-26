use std::path::{Path, PathBuf};

/// Application data folder name under `%LOCALAPPDATA%`.
pub const APP_DATA_DIR_NAME: &str = "WinNotch";

/// Returns the default WinNotch local application data directory (`%LOCALAPPDATA%/WinNotch`).
pub fn default_data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_DATA_DIR_NAME)
}

/// Strips Windows verbatim prefixes (`\\?\`, `\\?\UNC\`) for readable display and key consistency.
pub fn strip_verbatim_prefix(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        raw.to_owned()
    }
}

/// Normalizes a path into a deduplication key without touching the filesystem.
///
/// Strips Windows verbatim prefixes, normalizes path separators and trailing slashes,
/// and folds Unicode case on Windows so equivalent paths compare identically.
pub fn normalize_path_key_lexical(path: &Path) -> String {
    let raw = strip_verbatim_prefix(&path.to_string_lossy());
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

/// Normalizes a filesystem path into a canonical deduplication key.
///
/// Attempts `std::fs::canonicalize` first (falling back to the original path if it
/// does not exist), then applies [`normalize_path_key_lexical`].
pub fn normalize_path_key(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    normalize_path_key_lexical(&resolved)
}
