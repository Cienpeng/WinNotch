use std::path::{Path, PathBuf};

use crate::model::{AgentKind, AgentStatusError};

use super::file_drop::{
    hash_fingerprint_line, inspect_dropped_plugin_dir, install_dropped_plugin_dir,
    remove_dropped_plugin_dir,
};
use super::{HookInstaller, HookStatus, WIN_NOTCH_HTTP_MARKER};

const PLUGIN_DIR_NAME: &str = "winnotch";
const PLUGIN_FILES: &[&str] = &["plugin.yaml", "__init__.py"];

/// Standalone plugin directory installer for Hermes (`~/.hermes/plugins/winnotch/`).
///
/// Never modifies `~/.hermes/config.yaml` to preserve YAML comments and `${VAR}` references.
pub struct HermesHookInstaller {
    root_override: Option<PathBuf>,
}

impl Default for HermesHookInstaller {
    fn default() -> Self {
        Self::new()
    }
}

impl HermesHookInstaller {
    /// Creates an installer targeting `~/.hermes/plugins/winnotch/`.
    pub const fn new() -> Self {
        Self {
            root_override: None,
        }
    }

    /// Creates an installer targeting a custom Hermes root directory (used by isolated unit tests).
    #[cfg(test)]
    pub(super) fn with_root(root_dir: PathBuf) -> Self {
        Self {
            root_override: Some(root_dir),
        }
    }

    fn resolve_root(&self) -> Option<PathBuf> {
        if let Some(custom) = &self.root_override {
            return Some(custom.clone());
        }
        Some(dirs::home_dir()?.join(".hermes"))
    }

    fn resolve_plugin_dir(&self) -> Option<PathBuf> {
        Some(self.resolve_root()?.join("plugins").join(PLUGIN_DIR_NAME))
    }
}

impl HookInstaller for HermesHookInstaller {
    fn agent(&self) -> AgentKind {
        AgentKind::Hermes
    }

    fn config_path(&self) -> Option<PathBuf> {
        self.resolve_plugin_dir()
    }

    fn detect_dir(&self) -> bool {
        self.resolve_root().is_some_and(|p| p.is_dir())
    }

    fn status(&self, _current_exe: &Path, port: u16) -> HookStatus {
        let root = self.resolve_root();
        let plugin_dir = root
            .as_deref()
            .map(|r| r.join("plugins").join(PLUGIN_DIR_NAME));
        inspect_dropped_plugin_dir(root.as_deref(), plugin_dir.as_deref(), PLUGIN_FILES, port)
    }

    fn install(&self, _current_exe: &Path, port: u16) -> Result<(), AgentStatusError> {
        let root = self
            .resolve_root()
            .ok_or(AgentStatusError::HomeDirUnavailable)?;
        let plugin_dir = root.join("plugins").join(PLUGIN_DIR_NAME);
        let files = [
            ("plugin.yaml", render_hermes_yaml(port)),
            ("__init__.py", render_hermes_python(port)),
        ];
        install_dropped_plugin_dir(&root, &plugin_dir, &files)
    }

    fn remove(&self) -> Result<(), AgentStatusError> {
        let plugin_dir = self.resolve_plugin_dir();
        remove_dropped_plugin_dir(plugin_dir.as_deref(), PLUGIN_FILES)
    }
}

fn render_hermes_yaml(port: u16) -> String {
    let header = hash_fingerprint_line(port);
    format!(
        r#"{header}
name: winnotch
version: "1.0.0"
provides_hooks:
  - pre_tool_call
  - post_tool_call
  - pre_approval_request
  - on_human_input_request
"#
    )
}

fn render_hermes_python(port: u16) -> String {
    let header = hash_fingerprint_line(port);
    format!(
        r#"{header}
import json
import threading
import urllib.request

_ENDPOINT = "http://127.0.0.1:{port}/agent/event?source=hermes&{WIN_NOTCH_HTTP_MARKER}"


def _extract_session_id(args, kwargs):
    for key in ("session_id", "session"):
        val = kwargs.get(key)
        if isinstance(val, str) and val.strip():
            return val.strip()
    if args and isinstance(args[0], dict):
        for key in ("session_id", "session"):
            val = args[0].get(key)
            if isinstance(val, str) and val.strip():
                return val.strip()
    return "default"


def _send(state, session_id):
    try:
        payload = json.dumps({{
            "agent": "hermes",
            "session_id": session_id,
            "state": state,
        }}).encode("utf-8")
        req = urllib.request.Request(
            _ENDPOINT,
            data=payload,
            headers={{"Content-Type": "application/json"}},
            method="POST",
        )
        with urllib.request.urlopen(req, timeout=0.2):
            pass
    except Exception:
        pass


def _report(state, args, kwargs):
    session_id = _extract_session_id(args, kwargs)
    try:
        thread = threading.Thread(target=_send, args=(state, session_id), daemon=True)
        thread.start()
    except Exception:
        pass


def register(ctx):
    def _on_working(*args, **kwargs):
        _report("working", args, kwargs)

    def _on_waiting(*args, **kwargs):
        _report("waiting", args, kwargs)

    ctx.register_hook("pre_tool_call", _on_working)
    ctx.register_hook("post_tool_call", _on_working)
    ctx.register_hook("pre_approval_request", _on_waiting)
    ctx.register_hook("on_human_input_request", _on_waiting)
"#
    )
}
