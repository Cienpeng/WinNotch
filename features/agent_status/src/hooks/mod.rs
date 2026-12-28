mod antigravity;
mod claude;
mod codex;
mod file_drop;
#[cfg(test)]
#[path = "../../../../tests/agent_status/hooks/file_drop_tests.rs"]
mod file_drop_tests;
mod hermes;
mod json_ops;
mod opencode;
mod pi_shared;

use std::path::{Path, PathBuf};

use crate::model::{AgentKind, AgentStatusError};

pub use antigravity::AntigravityHookInstaller;
pub use claude::ClaudeHookInstaller;
pub use codex::CodexHookInstaller;
pub use file_drop::WIN_NOTCH_FILE_MARKER;
pub use hermes::HermesHookInstaller;
pub use opencode::OpenCodeHookInstaller;
pub use pi_shared::PiExtensionInstaller;

use json_ops::{
    append_hook_entry, collect_owned_hooks, inspect_command_hooks, install_command_hooks,
    is_owned_command_hook, is_owned_http_hook, read_json_object, remove_hooks_with,
    remove_owned_hooks, write_json_atomic,
};

/// Ownership fingerprint embedded inside HTTP hook URLs managed by WinNotch.
pub const WIN_NOTCH_HTTP_MARKER: &str = "managed_by=winnotch";

/// Ownership fingerprint CLI flag embedded inside command hooks managed by WinNotch.
pub const WIN_NOTCH_CLI_FLAG: &str = "--winnotch-hook";

/// Live installation inspection status for one agent tool's hook configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookStatus {
    Installed,
    NotInstalled,
    PathChanged,
    DirNotFound,
    InvalidJson(String),
}

impl HookStatus {
    /// Returns a concise Chinese badge label for the settings center UI.
    pub const fn badge_label(&self) -> &'static str {
        match self {
            Self::Installed => "已接入",
            Self::NotInstalled => "未配置",
            Self::PathChanged => "路径已变更(需更新)",
            Self::DirNotFound => "未检测到目录",
            Self::InvalidJson(_) => "配置格式异常",
        }
    }
}

/// Snapshot combining an agent's hook status with its displayable configuration path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentHookInfo {
    agent: AgentKind,
    status: HookStatus,
    path_display: String,
}

impl AgentHookInfo {
    /// Returns the agent tool kind.
    pub const fn agent(&self) -> AgentKind {
        self.agent
    }

    /// Returns the detected hook status.
    pub const fn status(&self) -> &HookStatus {
        &self.status
    }

    /// Returns a human-readable config file path string.
    pub fn path_display(&self) -> &str {
        &self.path_display
    }
}

/// Result summary for a single or batch hook install/remove operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookActionReport {
    agent: AgentKind,
    outcome: Result<(), String>,
}

impl HookActionReport {
    /// Returns the agent tool affected.
    pub const fn agent(&self) -> AgentKind {
        self.agent
    }

    /// Returns `Ok(())` on success or an explanatory error message on failure.
    pub fn outcome(&self) -> Result<(), &str> {
        match &self.outcome {
            Ok(()) => Ok(()),
            Err(err) => Err(err.as_str()),
        }
    }
}

/// Unified lossless JSON hook management protocol for each supported agent CLI.
pub trait HookInstaller {
    fn agent(&self) -> AgentKind;
    fn config_path(&self) -> Option<PathBuf>;
    fn detect_dir(&self) -> bool;
    fn status(&self, current_exe: &Path, port: u16) -> HookStatus;
    fn install(&self, current_exe: &Path, port: u16) -> Result<(), AgentStatusError>;
    fn remove(&self) -> Result<(), AgentStatusError>;
}

/// Returns the default hook installer for the requested [`AgentKind`].
pub fn installer_for(agent: AgentKind) -> Box<dyn HookInstaller> {
    match agent {
        AgentKind::Antigravity => Box::new(AntigravityHookInstaller::default()),
        AgentKind::ClaudeCode => Box::new(ClaudeHookInstaller::default()),
        AgentKind::Codex => Box::new(CodexHookInstaller::default()),
        AgentKind::OpenCode => Box::new(OpenCodeHookInstaller::default()),
        AgentKind::Pi => Box::new(PiExtensionInstaller::new_pi()),
        AgentKind::OhMyPi => Box::new(PiExtensionInstaller::new_oh_my_pi()),
        AgentKind::Hermes => Box::new(HermesHookInstaller::default()),
    }
}

/// Inspects a single agent's hook configuration against `current_exe` and `port`.
pub fn inspect_hook(agent: AgentKind, current_exe: &Path, port: u16) -> AgentHookInfo {
    let installer = installer_for(agent);
    let path_display = installer
        .config_path()
        .map_or_else(|| "未知路径".to_owned(), display_short_path);
    let status = installer.status(current_exe, port);
    AgentHookInfo {
        agent,
        status,
        path_display,
    }
}

/// Inspects all supported agents in display order.
pub fn inspect_all_hooks(current_exe: &Path, port: u16) -> Vec<AgentHookInfo> {
    AgentKind::ALL
        .into_iter()
        .map(|agent| inspect_hook(agent, current_exe, port))
        .collect()
}

/// Safely installs (or idempotently refreshes) WinNotch hooks for one agent.
pub fn install_hook(
    agent: AgentKind,
    current_exe: &Path,
    port: u16,
) -> Result<(), AgentStatusError> {
    installer_for(agent).install(current_exe, port)
}

/// Safely removes only WinNotch-managed hooks for one agent.
pub fn remove_hook(agent: AgentKind) -> Result<(), AgentStatusError> {
    installer_for(agent).remove()
}

/// Batch installs WinNotch hooks for every agent whose config directory exists.
pub fn install_all_hooks(current_exe: &Path, port: u16) -> Vec<HookActionReport> {
    AgentKind::ALL
        .into_iter()
        .filter_map(|agent| {
            let installer = installer_for(agent);
            if !installer.detect_dir() {
                return None;
            }
            let outcome = installer
                .install(current_exe, port)
                .map_err(|err| err.to_string());
            Some(HookActionReport { agent, outcome })
        })
        .collect()
}

/// Batch removes WinNotch hooks ONLY from tools currently in `Installed` or `PathChanged` state.
pub fn remove_all_hooks() -> Vec<HookActionReport> {
    let empty_exe = Path::new("");
    AgentKind::ALL
        .into_iter()
        .filter_map(|agent| {
            let installer = installer_for(agent);
            if !matches!(
                installer.status(empty_exe, 0),
                HookStatus::Installed | HookStatus::PathChanged
            ) {
                return None;
            }
            let outcome = installer.remove().map_err(|err| err.to_string());
            Some(HookActionReport { agent, outcome })
        })
        .collect()
}

/// Extracts optional `(session_id, summary)` metadata from a JSON object piped to hook CLI stdin.
pub fn parse_hook_stdin_metadata(bytes: &[u8]) -> (Option<String>, Option<String>) {
    if bytes.is_empty() {
        return (None, None);
    }
    let Ok(serde_json::Value::Object(map)) = serde_json::from_slice::<serde_json::Value>(bytes)
    else {
        return (None, None);
    };
    let session = map
        .get("session_id")
        .or_else(|| map.get("sessionId"))
        .or_else(|| map.get("session"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let summary = map
        .get("summary")
        .or_else(|| map.get("message"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    (session, summary)
}

/// Serializes a loopback `/agent/event` JSON payload for `--winnotch-hook` reporters.
pub fn build_hook_event_payload(
    agent: &str,
    state: &str,
    session: Option<&str>,
    summary: Option<&str>,
) -> String {
    let mut obj = serde_json::Map::new();
    obj.insert("agent".to_owned(), serde_json::json!(agent));
    obj.insert("state".to_owned(), serde_json::json!(state));
    if let Some(s) = session.map(str::trim).filter(|s| !s.is_empty()) {
        obj.insert("session_id".to_owned(), serde_json::json!(s));
    }
    if let Some(s) = summary.map(str::trim).filter(|s| !s.is_empty()) {
        obj.insert("summary".to_owned(), serde_json::json!(s));
    }
    serde_json::Value::Object(obj).to_string()
}

fn display_short_path(path: PathBuf) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rel) = path.strip_prefix(&home)
    {
        return format!("~\\{}", rel.display());
    }
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
#[path = "../../../../tests/agent_status/hooks/mod_tests.rs"]
mod tests;
