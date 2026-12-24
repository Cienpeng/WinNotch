use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::model::{AgentKind, AgentStatusError};

use super::{HookStatus, WIN_NOTCH_CLI_FLAG, WIN_NOTCH_HTTP_MARKER};

pub(super) fn read_json_object(path: &Path) -> Result<Option<Value>, AgentStatusError> {
    let raw = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(AgentStatusError::Io(err.to_string())),
    };
    if raw.trim().is_empty() {
        return Err(AgentStatusError::InvalidJson("文件内容为空".to_owned()));
    }
    let value: Value =
        serde_json::from_str(&raw).map_err(|err| AgentStatusError::InvalidJson(err.to_string()))?;
    if !value.is_object() {
        return Err(AgentStatusError::InvalidJson(
            "根节点不是 JSON 对象".to_owned(),
        ));
    }
    Ok(Some(value))
}

pub(super) fn write_json_atomic(path: &Path, value: &Value) -> Result<(), AgentStatusError> {
    let mut serialized = serde_json::to_string_pretty(value)
        .map_err(|err| AgentStatusError::InvalidJson(err.to_string()))?;
    serialized.push('\n');
    write_text_atomic(path, &serialized)
}

pub(super) fn write_text_atomic(path: &Path, content: &str) -> Result<(), AgentStatusError> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| AgentStatusError::Io(err.to_string()))?;
    }

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        ".{}.{}.{}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("winnotch.tmp"),
        std::process::id(),
        seq
    );
    let tmp_path = path.with_file_name(tmp_name);
    let write_res = (|| -> Result<(), std::io::Error> {
        let mut file = std::fs::File::create(&tmp_path)?;
        file.write_all(content.as_bytes())?;
        file.flush()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(AgentStatusError::Io(err.to_string()));
    }

    let mut last_err = None;
    for attempt in 0..3 {
        match std::fs::rename(&tmp_path, path) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied && attempt < 2 => {
                last_err = Some(err);
                std::thread::sleep(Duration::from_millis(15 * (attempt as u64 + 1)));
            }
            Err(err) => {
                last_err = Some(err);
                break;
            }
        }
    }
    let _ = std::fs::remove_file(&tmp_path);
    Err(AgentStatusError::Io(
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "原子重命名失败".to_owned()),
    ))
}

/// Removes ONLY hook entries matching `is_owned`.
/// Empty wrapper objects or empty event arrays are deleted ONLY if this call removed an entry from them.
pub(super) fn remove_owned_hooks(root: &mut Value, is_owned: impl Fn(&Value) -> bool) -> usize {
    let Some(root_obj) = root.as_object_mut() else {
        return 0;
    };
    let Some(hooks_obj) = root_obj.get_mut("hooks").and_then(Value::as_object_mut) else {
        return 0;
    };

    let mut total_removed = 0;
    let mut empty_events_to_remove = Vec::new();

    for (event_name, event_val) in hooks_obj.iter_mut() {
        let Some(groups) = event_val.as_array_mut() else {
            continue;
        };
        let mut removed_in_event = 0;
        let mut idx = 0;
        while idx < groups.len() {
            let group = &mut groups[idx];
            if let Some(inner_hooks) = group.get_mut("hooks").and_then(Value::as_array_mut) {
                let before = inner_hooks.len();
                inner_hooks.retain(|entry| !is_owned(entry));
                let removed = before.saturating_sub(inner_hooks.len());
                removed_in_event += removed;
                if removed > 0 && inner_hooks.is_empty() {
                    groups.remove(idx);
                    continue;
                }
            } else if is_owned(group) {
                removed_in_event += 1;
                groups.remove(idx);
                continue;
            }
            idx += 1;
        }
        total_removed += removed_in_event;
        if removed_in_event > 0 && groups.is_empty() {
            empty_events_to_remove.push(event_name.clone());
        }
    }

    for event_name in empty_events_to_remove {
        hooks_obj.remove(&event_name);
    }
    total_removed
}

pub(super) fn append_hook_entry(
    root: &mut Value,
    event_name: &str,
    entry: Value,
) -> Result<(), AgentStatusError> {
    let root_obj = root
        .as_object_mut()
        .ok_or_else(|| AgentStatusError::UnexpectedSchema("根节点不是对象".to_owned()))?;
    let hooks_val = root_obj
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()));
    let hooks_obj = hooks_val
        .as_object_mut()
        .ok_or_else(|| AgentStatusError::UnexpectedSchema("hooks 字段不是对象".to_owned()))?;
    let event_val = hooks_obj
        .entry(event_name)
        .or_insert_with(|| Value::Array(Vec::new()));
    let event_arr = event_val.as_array_mut().ok_or_else(|| {
        AgentStatusError::UnexpectedSchema(format!("hooks.{event_name} 字段不是数组"))
    })?;
    event_arr.push(json!({ "hooks": [entry] }));
    Ok(())
}

pub(super) fn collect_owned_hooks(
    root: &Value,
    is_owned: impl Fn(&Value) -> bool,
) -> Vec<(&str, &Value)> {
    let Some(hooks_obj) = root.get("hooks").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (event_name, event_val) in hooks_obj {
        let Some(groups) = event_val.as_array() else {
            continue;
        };
        for group in groups {
            if let Some(inner_hooks) = group.get("hooks").and_then(Value::as_array) {
                for entry in inner_hooks {
                    if is_owned(entry) {
                        found.push((event_name.as_str(), entry));
                    }
                }
            } else if is_owned(group) {
                found.push((event_name.as_str(), group));
            }
        }
    }
    found
}

pub(super) fn is_owned_http_hook(entry: &Value) -> bool {
    entry
        .get("url")
        .and_then(Value::as_str)
        .is_some_and(|url| url.contains(WIN_NOTCH_HTTP_MARKER))
}

pub(super) fn is_owned_command_hook(entry: &Value) -> bool {
    entry
        .get("command")
        .and_then(Value::as_str)
        .is_some_and(|cmd| cmd.contains(WIN_NOTCH_CLI_FLAG))
}

pub(super) fn format_cli_command(exe_path: &Path, agent: AgentKind, state: &str) -> String {
    let exe_str = exe_path.to_string_lossy();
    format!(
        "\"{exe_str}\" {WIN_NOTCH_CLI_FLAG} --agent {} --state {state}",
        agent.as_str()
    )
}

pub(super) fn extract_exe_from_command(cmd: &str) -> Option<&str> {
    let trimmed = cmd.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        Some(&rest[..end])
    } else {
        trimmed.split_whitespace().next()
    }
}

pub(super) fn paths_equivalent(a: &str, b: &Path) -> bool {
    let norm = |s: &str| {
        let replaced = s.trim().replace('/', "\\");
        if cfg!(windows) {
            replaced.to_ascii_lowercase()
        } else {
            replaced
        }
    };
    norm(a) == norm(&b.to_string_lossy())
}

pub(super) fn install_command_hooks(
    path: &Path,
    agent: AgentKind,
    mappings: &[(&str, &str)],
    current_exe: &Path,
) -> Result<(), AgentStatusError> {
    let parent = path
        .parent()
        .ok_or_else(|| AgentStatusError::DirNotFound(path.to_string_lossy().into_owned()))?;
    if !parent.is_dir() {
        return Err(AgentStatusError::DirNotFound(
            parent.to_string_lossy().into_owned(),
        ));
    }
    let mut root = read_json_object(path)?.unwrap_or_else(|| json!({}));
    remove_owned_hooks(&mut root, is_owned_command_hook);
    for (event_name, state) in mappings {
        let cmd = format_cli_command(current_exe, agent, state);
        append_hook_entry(
            &mut root,
            event_name,
            json!({
                "type": "command",
                "command": cmd,
            }),
        )?;
    }
    write_json_atomic(path, &root)
}

pub(super) fn inspect_command_hooks(
    path: Option<&Path>,
    expected_count: usize,
    current_exe: &Path,
) -> HookStatus {
    let Some(path) = path else {
        return HookStatus::DirNotFound;
    };
    let Some(parent) = path.parent() else {
        return HookStatus::DirNotFound;
    };
    if !parent.is_dir() {
        return HookStatus::DirNotFound;
    }
    let root = match read_json_object(path) {
        Ok(Some(v)) => v,
        Ok(None) => return HookStatus::NotInstalled,
        Err(AgentStatusError::InvalidJson(msg)) => return HookStatus::InvalidJson(msg),
        Err(err) => return HookStatus::InvalidJson(err.to_string()),
    };
    let owned = collect_owned_hooks(&root, is_owned_command_hook);
    if owned.is_empty() {
        return HookStatus::NotInstalled;
    }
    let all_match_exe = owned.iter().all(|(_, entry)| {
        entry
            .get("command")
            .and_then(Value::as_str)
            .and_then(extract_exe_from_command)
            .is_some_and(|exe| paths_equivalent(exe, current_exe))
    });
    if !all_match_exe || owned.len() != expected_count {
        HookStatus::PathChanged
    } else {
        HookStatus::Installed
    }
}

pub(super) fn remove_hooks_with(
    path: Option<&Path>,
    is_owned: impl Fn(&Value) -> bool,
) -> Result<(), AgentStatusError> {
    let Some(path) = path else {
        return Err(AgentStatusError::HomeDirUnavailable);
    };
    let Some(mut root) = read_json_object(path)? else {
        return Ok(());
    };
    let removed = remove_owned_hooks(&mut root, is_owned);
    if removed > 0 {
        write_json_atomic(path, &root)?;
    }
    Ok(())
}
