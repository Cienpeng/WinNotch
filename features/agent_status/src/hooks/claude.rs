use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::model::{AgentKind, AgentStatusError};

use super::{
    HookInstaller, HookStatus, WIN_NOTCH_HTTP_MARKER, append_hook_entry, collect_owned_hooks,
    is_owned_http_hook, read_json_object, remove_hooks_with, remove_owned_hooks, write_json_atomic,
};

const CLAUDE_EVENT_MAP: &[(&str, &str)] = &[
    ("UserPromptSubmit", "working"),
    ("PermissionRequest", "waiting"),
    ("Stop", "done"),
    ("StopFailure", "error"),
];

/// Lossless native HTTP hook installer for Claude Code (`~/.claude/settings.json`).
pub struct ClaudeHookInstaller {
    path_override: Option<PathBuf>,
}

impl Default for ClaudeHookInstaller {
    fn default() -> Self {
        Self::new()
    }
}

impl ClaudeHookInstaller {
    /// Creates an installer targeting `~/.claude/settings.json`.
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
        Some(dirs::home_dir()?.join(".claude").join("settings.json"))
    }
}

impl HookInstaller for ClaudeHookInstaller {
    fn agent(&self) -> AgentKind {
        AgentKind::ClaudeCode
    }

    fn config_path(&self) -> Option<PathBuf> {
        self.resolve_path()
    }

    fn detect_dir(&self) -> bool {
        self.resolve_path()
            .and_then(|p| p.parent().map(Path::is_dir))
            .unwrap_or(false)
    }

    fn status(&self, _current_exe: &Path, port: u16) -> HookStatus {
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
        let owned = collect_owned_hooks(&root, is_owned_http_hook);
        if owned.is_empty() {
            return HookStatus::NotInstalled;
        }
        let expected_prefix = format!("http://127.0.0.1:{port}/agent/event?");
        let all_match_port = owned.iter().all(|(_, entry)| {
            entry
                .get("url")
                .and_then(Value::as_str)
                .is_some_and(|u| u.starts_with(&expected_prefix))
        });
        if !all_match_port || owned.len() != CLAUDE_EVENT_MAP.len() {
            HookStatus::PathChanged
        } else {
            HookStatus::Installed
        }
    }

    fn install(&self, _current_exe: &Path, port: u16) -> Result<(), AgentStatusError> {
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
        remove_owned_hooks(&mut root, is_owned_http_hook);
        for (event_name, state) in CLAUDE_EVENT_MAP {
            let url = format!(
                "http://127.0.0.1:{port}/agent/event?source=claude&state={state}&{WIN_NOTCH_HTTP_MARKER}"
            );
            append_hook_entry(
                &mut root,
                event_name,
                json!({
                    "type": "http",
                    "url": url,
                }),
            )?;
        }
        write_json_atomic(&path, &root)
    }

    fn remove(&self) -> Result<(), AgentStatusError> {
        let path = self.resolve_path();
        remove_hooks_with(path.as_deref(), is_owned_http_hook)
    }
}
