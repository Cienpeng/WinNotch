use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Maximum recursive directory traversal depth when expanding dropped folders.
pub const DEFAULT_MAX_DEPTH: usize = 6;

/// Maximum number of regular files collected from dropped paths.
pub const DEFAULT_MAX_FILES: usize = 256;

/// Result of safely expanding dropped files and folders for lock inspection.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExpandedTargets {
    pub files: Vec<PathBuf>,
    pub skipped_symlinks: usize,
    pub truncated: bool,
}

/// Expands dropped files and folders into deduplicated regular file paths using default limits.
pub fn expand_targets(inputs: &[PathBuf]) -> ExpandedTargets {
    expand_targets_with_limits(inputs, DEFAULT_MAX_DEPTH, DEFAULT_MAX_FILES)
}

/// Expands dropped files and folders iteratively with explicit depth and file-count bounds.
///
/// Symbolic links (and Windows reparse points/junctions) are skipped without traversal.
pub fn expand_targets_with_limits(
    inputs: &[PathBuf],
    max_depth: usize,
    max_files: usize,
) -> ExpandedTargets {
    let mut out = ExpandedTargets::default();
    if inputs.is_empty() || max_files == 0 {
        if !inputs.is_empty() {
            out.truncated = true;
        }
        return out;
    }

    let mut seen_files: HashSet<String> = HashSet::new();
    let mut seen_dirs: HashSet<String> = HashSet::new();
    let mut dir_stack: Vec<(PathBuf, usize)> = Vec::new();

    for path in inputs {
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            continue;
        };
        if is_symlink_or_reparse(&meta) {
            out.skipped_symlinks += 1;
            continue;
        }
        if meta.is_file() {
            if !push_unique_file(path, &mut seen_files, &mut out.files, max_files) {
                out.truncated = true;
                return out;
            }
        } else if meta.is_dir() {
            let key = normalize_path_key(path);
            if seen_dirs.insert(key) {
                dir_stack.push((path.clone(), 0));
            }
        }
    }

    while let Some((dir, depth)) = dir_stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let child = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&child) else {
                continue;
            };
            if is_symlink_or_reparse(&meta) {
                out.skipped_symlinks += 1;
                continue;
            }
            if meta.is_file() {
                if !push_unique_file(&child, &mut seen_files, &mut out.files, max_files) {
                    out.truncated = true;
                    return out;
                }
            } else if meta.is_dir() {
                if depth < max_depth {
                    let key = normalize_path_key(&child);
                    if seen_dirs.insert(key) {
                        dir_stack.push((child, depth + 1));
                    }
                } else {
                    out.truncated = true;
                }
            }
        }
    }

    out
}

/// Formats a compact single-line summary for the dropped target header.
pub fn format_target_summary(targets: &[PathBuf]) -> String {
    let Some(first) = targets.first() else {
        return String::new();
    };
    let label = display_name(first);
    if targets.len() == 1 {
        label
    } else {
        format!("{label} 等 {} 项", targets.len())
    }
}

/// Formats a tooltip listing the inspected target path(s).
pub fn format_targets_tooltip(targets: &[PathBuf]) -> String {
    const MAX_LINES: usize = 5;
    if targets.is_empty() {
        return String::new();
    }
    let mut lines: Vec<String> = targets
        .iter()
        .take(MAX_LINES)
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    if targets.len() > MAX_LINES {
        lines.push(format!("… 共 {} 项", targets.len()));
    }
    lines.join("\n")
}

fn push_unique_file(
    path: &Path,
    seen: &mut HashSet<String>,
    files: &mut Vec<PathBuf>,
    max_files: usize,
) -> bool {
    let key = normalize_path_key(path);
    if key.is_empty() || seen.contains(&key) {
        return true;
    }
    if files.len() >= max_files {
        return false;
    }
    seen.insert(key);
    files.push(path.to_path_buf());
    true
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn is_symlink_or_reparse(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn normalize_path_key(path: &Path) -> String {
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

fn strip_verbatim_prefix(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        raw.to_owned()
    }
}
