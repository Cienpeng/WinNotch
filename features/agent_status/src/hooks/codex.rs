use std::path::{Path, PathBuf};

use crate::model::{AgentKind, AgentStatusError};

use super::{
    HookInstaller, HookStatus, inspect_command_hooks, install_command_hooks, is_owned_command_hook,
    remove_hooks_with,
};

const CODEX_EVENT_MAP: &[(&str, &str)] = &[
    ("UserPromptSubmit", "working"),
    ("PermissionRequest", "waiting"),
    ("Stop", "done"),
    ("Interrupt", "idle"),
];

/// Lossless command hook installer for Codex (`~/.codex/hooks.json`).
pub struct CodexHookInstaller {
    path_override: Option<PathBuf>,
}

impl Default for CodexHookInstaller {
    fn default() -> Self {
        Self::new()
    }
}

impl CodexHookInstaller {
    /// Creates an installer targeting `~/.codex/hooks.json`.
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
        Some(dirs::home_dir()?.join(".codex").join("hooks.json"))
    }
}

impl HookInstaller for CodexHookInstaller {
    fn agent(&self) -> AgentKind {
        AgentKind::Codex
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
        let path = self.resolve_path();
        inspect_command_hooks(path.as_deref(), CODEX_EVENT_MAP.len(), current_exe)
    }

    fn install(&self, current_exe: &Path, _port: u16) -> Result<(), AgentStatusError> {
        let path = self
            .resolve_path()
            .ok_or(AgentStatusError::HomeDirUnavailable)?;
        install_command_hooks(&path, AgentKind::Codex, CODEX_EVENT_MAP, current_exe)
    }

    fn remove(&self) -> Result<(), AgentStatusError> {
        let path = self.resolve_path();
        remove_hooks_with(path.as_deref(), is_owned_command_hook)
    }
}
