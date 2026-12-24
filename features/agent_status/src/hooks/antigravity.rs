use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::model::{AgentKind, AgentStatusError};

use super::json_ops::{
    collect_owned_hooks, extract_exe_from_command, is_owned_command_hook, paths_equivalent,
    read_json_object, remove_owned_hooks, write_json_atomic,
};
use super::{HookInstaller, HookStatus, WIN_NOTCH_CLI_FLAG};

const WIN_NOTCH_KEY: &str = "winnotch";
const HANDLER_TIMEOUT_SECS: u64 = 5;

const ANTIGRAVITY_EVENT_MAP: &[(&str, &str)] = &[
    ("SessionStart", "working"),
    ("PreInvocation", "working"),
    ("Stop", "done"),
];

/// Lossless native command hook installer for Antigravity (`~/.gemini/config/hooks.json`).
///
/// Writes a top-level `"winnotch"` named hook object with flat event handler arrays
/// (never wrapping under an outer `"hooks"` object or nested `{ "hooks": [...] }`).
pub struct AntigravityHookInstaller {
    path_override: Option<PathBuf>,
}

impl Default for AntigravityHookInstaller {
    fn default() -> Self {
        Self::new()
    }
}

impl AntigravityHookInstaller {
    /// Creates an installer targeting `~/.gemini/config/hooks.json`.
    pub const fn new() -> Self {
        Self {
            path_override: None,
        }
    }

    /// Creates an installer targeting a custom file path (used by isolated unit tests).
    #[cfg(test)]
    pub(super) fn with_path(path: PathBuf) -> Self {
        Self {
            path_override: Some(path),
        }
    }

    fn resolve_path(&self) -> Option<PathBuf> {
        if let Some(custom) = &self.path_override {
            return Some(custom.clone());
        }
        Some(
            dirs::home_dir()?
                .join(".gemini")
                .join("config")
                .join("hooks.json"),
        )
    }
}

impl HookInstaller for AntigravityHookInstaller {
    fn agent(&self) -> AgentKind {
        AgentKind::Antigravity
    }

    fn config_path(&self) -> Option<PathBuf> {
        self.resolve_path()
    }

    fn detect_dir(&self) -> bool {
        self.resolve_path()
            .and_then(|p| p.parent().map(Path::is_dir))
            .unwrap_or(false)
    }

    fn status(&self, current_exe: &Path, _port: u16) -> HookStatus {
        let Some(path) = self.resolve_path() else {
            return HookStatus::DirNotFound;
        };
        let Some(parent) = path.parent() else {
            return HookStatus::DirNotFound;
        };
        if !parent.is_dir() {
            return HookStatus::DirNotFound;
        }
        let root = match read_json_object(&path) {
            Ok(Some(v)) => v,
            Ok(None) => return HookStatus::NotInstalled,
            Err(AgentStatusError::InvalidJson(msg)) => return HookStatus::InvalidJson(msg),
            Err(err) => return HookStatus::InvalidJson(err.to_string()),
        };

        let has_legacy = !collect_owned_hooks(&root, is_owned_command_hook).is_empty();
        let Some(entry) = root.get(WIN_NOTCH_KEY) else {
            return if has_legacy {
                HookStatus::PathChanged
            } else {
                HookStatus::NotInstalled
            };
        };

        if !named_entry_has_marker(entry) {
            return HookStatus::InvalidJson(
                "顶层 winnotch 节点非 WinNotch 托管，已受保护".to_owned(),
            );
        }
        if !has_legacy && is_named_entry_current(entry, current_exe) {
            HookStatus::Installed
        } else {
            HookStatus::PathChanged
        }
    }

    fn install(&self, current_exe: &Path, _port: u16) -> Result<(), AgentStatusError> {
        let path = self
            .resolve_path()
            .ok_or(AgentStatusError::HomeDirUnavailable)?;
        let parent = path
            .parent()
            .ok_or_else(|| AgentStatusError::DirNotFound(path.to_string_lossy().into_owned()))?;
        if !parent.is_dir() {
            return Err(AgentStatusError::DirNotFound(
                parent.to_string_lossy().into_owned(),
            ));
        }

        let mut root = read_json_object(&path)?.unwrap_or_else(|| json!({}));
        if let Some(existing) = root.get(WIN_NOTCH_KEY)
            && !named_entry_has_marker(existing)
        {
            return Err(AgentStatusError::UnownedFileExists(format!(
                "{} (顶层 {WIN_NOTCH_KEY} 键)",
                path.display()
            )));
        }

        remove_legacy_hooks_wrapper(&mut root);
        let named = build_named_hook_object(current_exe);
        if let Some(root_obj) = root.as_object_mut() {
            root_obj.insert(WIN_NOTCH_KEY.to_owned(), named);
        } else {
            return Err(AgentStatusError::UnexpectedSchema(
                "根节点不是对象".to_owned(),
            ));
        }
        write_json_atomic(&path, &root)
    }

    fn remove(&self) -> Result<(), AgentStatusError> {
        let Some(path) = self.resolve_path() else {
            return Err(AgentStatusError::HomeDirUnavailable);
        };
        let Some(mut root) = read_json_object(&path)? else {
            return Ok(());
        };

        let mut changed = false;
        let has_unowned_named = root
            .get(WIN_NOTCH_KEY)
            .is_some_and(|val| !named_entry_has_marker(val));

        if let Some(root_obj) = root.as_object_mut()
            && !has_unowned_named
            && root_obj.remove(WIN_NOTCH_KEY).is_some()
        {
            changed = true;
        }
        if remove_legacy_hooks_wrapper(&mut root) > 0 {
            changed = true;
        }

        if changed {
            write_json_atomic(&path, &root)?;
        }
        if has_unowned_named {
            return Err(AgentStatusError::UnownedFileExists(format!(
                "{} (顶层 {WIN_NOTCH_KEY} 键)",
                path.display()
            )));
        }
        Ok(())
    }
}

/// Formats the Antigravity command line, wrapping `exe_path` in quotes ONLY when it contains spaces.
fn format_antigravity_command(exe_path: &Path, state: &str) -> String {
    let exe_str = exe_path.to_string_lossy();
    let formatted_exe = if exe_str.contains(' ') {
        format!("\"{exe_str}\"")
    } else {
        exe_str.into_owned()
    };
    format!("{formatted_exe} {WIN_NOTCH_CLI_FLAG} --agent antigravity --state {state}")
}

fn build_named_hook_object(current_exe: &Path) -> Value {
    let mut obj = Map::new();
    obj.insert("enabled".to_owned(), Value::Bool(true));
    for (event_name, state) in ANTIGRAVITY_EVENT_MAP {
        let cmd = format_antigravity_command(current_exe, state);
        obj.insert(
            (*event_name).to_owned(),
            json!([
                {
                    "type": "command",
                    "command": cmd,
                    "timeout": HANDLER_TIMEOUT_SECS,
                }
            ]),
        );
    }
    Value::Object(obj)
}

fn named_entry_has_marker(val: &Value) -> bool {
    let Some(obj) = val.as_object() else {
        return false;
    };
    obj.values().any(|v| {
        v.as_array()
            .is_some_and(|arr| arr.iter().any(is_owned_command_hook))
    })
}

fn is_named_entry_current(val: &Value, current_exe: &Path) -> bool {
    let Some(obj) = val.as_object() else {
        return false;
    };
    if obj.get("enabled").and_then(Value::as_bool) != Some(true) {
        return false;
    }
    let expect_quoted = current_exe.to_string_lossy().contains(' ');
    for (event_name, expected_state) in ANTIGRAVITY_EVENT_MAP {
        let Some(handlers) = obj.get(*event_name).and_then(Value::as_array) else {
            return false;
        };
        if handlers.len() != 1 {
            return false;
        }
        let handler = &handlers[0];
        if handler.get("type").and_then(Value::as_str) != Some("command") {
            return false;
        }
        if handler.get("timeout").and_then(Value::as_u64) != Some(HANDLER_TIMEOUT_SECS) {
            return false;
        }
        let Some(cmd) = handler.get("command").and_then(Value::as_str) else {
            return false;
        };
        if cmd.starts_with('"') != expect_quoted {
            return false;
        }
        if !cmd.contains(&format!("--state {expected_state}")) {
            return false;
        }
        let Some(exe) = extract_exe_from_command(cmd) else {
            return false;
        };
        if !paths_equivalent(exe, current_exe) {
            return false;
        }
    }
    true
}

/// Removes legacy WinNotch entries nested under top-level `"hooks"`,
/// dropping `"hooks"` itself only when this call emptied it.
fn remove_legacy_hooks_wrapper(root: &mut Value) -> usize {
    let removed = remove_owned_hooks(root, is_owned_command_hook);
    if removed > 0
        && let Some(root_obj) = root.as_object_mut()
        && root_obj
            .get("hooks")
            .and_then(Value::as_object)
            .is_some_and(Map::is_empty)
    {
        root_obj.remove("hooks");
    }
    removed
}

#[cfg(test)]
#[path = "../../../../tests/agent_status/hooks/antigravity_tests.rs"]
mod tests;
