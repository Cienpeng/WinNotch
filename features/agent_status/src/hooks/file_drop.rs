use std::path::Path;

use crate::model::AgentStatusError;

use super::HookStatus;
use super::json_ops::write_text_atomic;

/// Ownership fingerprint embedded in the first line of standalone plugin/script files.
pub const WIN_NOTCH_FILE_MARKER: &str = "managed-by: winnotch";

/// Formats a JS/TS first-line ownership fingerprint comment.
pub(super) fn js_fingerprint_line(port: u16) -> String {
    format!("// {WIN_NOTCH_FILE_MARKER} port={port}")
}

/// Formats a Python/YAML first-line ownership fingerprint comment.
pub(super) fn hash_fingerprint_line(port: u16) -> String {
    format!("# {WIN_NOTCH_FILE_MARKER} port={port}")
}

/// Checks whether the first line of `content` contains the WinNotch marker and parses `port=<u16>`.
fn inspect_content_ownership(content: &str) -> OwnershipState {
    let first_line = content.lines().next().unwrap_or("");
    let Some(after_marker) = first_line.split(WIN_NOTCH_FILE_MARKER).nth(1) else {
        return OwnershipState::Unowned;
    };
    let port = after_marker
        .split_whitespace()
        .find_map(|tok| tok.strip_prefix("port="))
        .and_then(|raw| raw.parse::<u16>().ok());
    OwnershipState::Owned { port }
}

enum OwnershipState {
    Owned { port: Option<u16> },
    Unowned,
}

fn read_ownership(path: &Path) -> Result<Option<OwnershipState>, AgentStatusError> {
    let raw = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(AgentStatusError::Io(err.to_string())),
    };
    Ok(Some(inspect_content_ownership(&raw)))
}

fn ensure_existing_file_owned(path: &Path) -> Result<(), AgentStatusError> {
    if !path.exists() {
        return Ok(());
    }
    match read_ownership(path)? {
        Some(OwnershipState::Owned { .. }) => Ok(()),
        Some(OwnershipState::Unowned) | None => Err(AgentStatusError::UnownedFileExists(
            path.to_string_lossy().into_owned(),
        )),
    }
}

/// Inspects a single standalone plugin/script file managed by WinNotch.
pub(super) fn inspect_dropped_file(
    root_dir: Option<&Path>,
    target: Option<&Path>,
    port: u16,
) -> HookStatus {
    let (Some(root_dir), Some(target)) = (root_dir, target) else {
        return HookStatus::DirNotFound;
    };
    if !root_dir.is_dir() {
        return HookStatus::DirNotFound;
    }
    match read_ownership(target) {
        Ok(None) => HookStatus::NotInstalled,
        Ok(Some(OwnershipState::Unowned)) => {
            HookStatus::InvalidJson("存在同名非 WinNotch 文件，已受保护".to_owned())
        }
        Ok(Some(OwnershipState::Owned { port: Some(p) })) if p == port => HookStatus::Installed,
        Ok(Some(OwnershipState::Owned { .. })) => HookStatus::PathChanged,
        Err(err) => HookStatus::InvalidJson(err.to_string()),
    }
}

/// Safely installs or idempotently refreshes a standalone plugin/script file.
///
/// Refuses to create `root_dir` if missing, and refuses to overwrite an existing
/// file lacking the first-line `managed-by: winnotch` fingerprint.
pub(super) fn install_dropped_file(
    root_dir: &Path,
    target: &Path,
    content: &str,
) -> Result<(), AgentStatusError> {
    if !root_dir.is_dir() {
        return Err(AgentStatusError::DirNotFound(
            root_dir.to_string_lossy().into_owned(),
        ));
    }
    ensure_existing_file_owned(target)?;
    write_text_atomic(target, content)
}

/// Safely removes a standalone plugin/script file only after verifying ownership.
pub(super) fn remove_dropped_file(target: Option<&Path>) -> Result<(), AgentStatusError> {
    let Some(target) = target else {
        return Err(AgentStatusError::HomeDirUnavailable);
    };
    if !target.exists() {
        return Ok(());
    }
    match read_ownership(target)? {
        Some(OwnershipState::Owned { .. }) => {
            std::fs::remove_file(target).map_err(|err| AgentStatusError::Io(err.to_string()))
        }
        Some(OwnershipState::Unowned) | None => Err(AgentStatusError::UnownedFileExists(
            target.to_string_lossy().into_owned(),
        )),
    }
}

/// Inspects a multi-file plugin directory (such as Hermes `plugins/winnotch/`).
pub(super) fn inspect_dropped_plugin_dir(
    root_dir: Option<&Path>,
    plugin_dir: Option<&Path>,
    file_names: &[&str],
    port: u16,
) -> HookStatus {
    let (Some(root_dir), Some(plugin_dir)) = (root_dir, plugin_dir) else {
        return HookStatus::DirNotFound;
    };
    if !root_dir.is_dir() {
        return HookStatus::DirNotFound;
    }
    if !plugin_dir.exists() {
        return HookStatus::NotInstalled;
    }
    if !plugin_dir.is_dir() {
        return HookStatus::InvalidJson("同名路径非目录，已受保护".to_owned());
    }

    let mut owned_count = 0usize;
    let mut all_match_port = true;
    for name in file_names {
        let file_path = plugin_dir.join(name);
        match read_ownership(&file_path) {
            Ok(None) => {}
            Ok(Some(OwnershipState::Unowned)) => {
                return HookStatus::InvalidJson(format!("存在非 WinNotch 文件：{name}"));
            }
            Ok(Some(OwnershipState::Owned { port: file_port })) => {
                owned_count += 1;
                if file_port != Some(port) {
                    all_match_port = false;
                }
            }
            Err(err) => return HookStatus::InvalidJson(err.to_string()),
        }
    }

    if owned_count == 0 {
        // Empty dir created externally or user placed unrelated files inside.
        let is_empty = std::fs::read_dir(plugin_dir)
            .map(|mut it| it.next().is_none())
            .unwrap_or(false);
        if is_empty {
            HookStatus::NotInstalled
        } else {
            HookStatus::InvalidJson("插件目录包含非 WinNotch 文件，已受保护".to_owned())
        }
    } else if owned_count == file_names.len() && all_match_port {
        HookStatus::Installed
    } else {
        HookStatus::PathChanged
    }
}

/// Safely installs a multi-file plugin directory after verifying no unowned file would be clobbered.
pub(super) fn install_dropped_plugin_dir(
    root_dir: &Path,
    plugin_dir: &Path,
    files: &[(&str, String)],
) -> Result<(), AgentStatusError> {
    if !root_dir.is_dir() {
        return Err(AgentStatusError::DirNotFound(
            root_dir.to_string_lossy().into_owned(),
        ));
    }
    if plugin_dir.exists() && !plugin_dir.is_dir() {
        return Err(AgentStatusError::UnownedFileExists(
            plugin_dir.to_string_lossy().into_owned(),
        ));
    }
    for (name, _) in files {
        ensure_existing_file_owned(&plugin_dir.join(name))?;
    }
    std::fs::create_dir_all(plugin_dir).map_err(|err| AgentStatusError::Io(err.to_string()))?;
    for (name, content) in files {
        write_text_atomic(&plugin_dir.join(name), content)?;
    }
    Ok(())
}

/// Safely removes only WinNotch-owned files inside a multi-file plugin directory, removing the
/// directory itself only when empty so unrelated user files are never deleted.
pub(super) fn remove_dropped_plugin_dir(
    plugin_dir: Option<&Path>,
    file_names: &[&str],
) -> Result<(), AgentStatusError> {
    let Some(plugin_dir) = plugin_dir else {
        return Err(AgentStatusError::HomeDirUnavailable);
    };
    if !plugin_dir.exists() {
        return Ok(());
    }
    if !plugin_dir.is_dir() {
        return Err(AgentStatusError::UnownedFileExists(
            plugin_dir.to_string_lossy().into_owned(),
        ));
    }
    let mut owned_files = Vec::new();
    for name in file_names {
        let file_path = plugin_dir.join(name);
        match read_ownership(&file_path)? {
            Some(OwnershipState::Owned { .. }) => owned_files.push(file_path),
            None => {}
            Some(OwnershipState::Unowned) => {
                return Err(AgentStatusError::UnownedFileExists(
                    file_path.to_string_lossy().into_owned(),
                ));
            }
        }
    }
    for file_path in owned_files {
        std::fs::remove_file(&file_path).map_err(|err| AgentStatusError::Io(err.to_string()))?;
    }
    let is_empty = std::fs::read_dir(plugin_dir)
        .map_err(|err| AgentStatusError::Io(err.to_string()))?
        .next()
        .is_none();
    if is_empty {
        std::fs::remove_dir(plugin_dir).map_err(|err| AgentStatusError::Io(err.to_string()))?;
    }
    Ok(())
}
