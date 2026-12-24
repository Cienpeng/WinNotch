use std::path::{Path, PathBuf};

use crate::model::{AgentKind, AgentStatusError};

use super::file_drop::{
    inspect_dropped_file, install_dropped_file, js_fingerprint_line, remove_dropped_file,
};
use super::{HookInstaller, HookStatus, WIN_NOTCH_HTTP_MARKER};

const PLUGIN_FILE_NAME: &str = "winnotch.js";

/// Standalone ES Module plugin installer for OpenCode (`~/.config/opencode/plugins/winnotch.js`).
pub struct OpenCodeHookInstaller {
    root_override: Option<PathBuf>,
}

impl Default for OpenCodeHookInstaller {
    fn default() -> Self {
        Self::new()
    }
}

impl OpenCodeHookInstaller {
    /// Creates an installer targeting `~/.config/opencode/plugins/winnotch.js`.
    pub const fn new() -> Self {
        Self {
            root_override: None,
        }
    }

    /// Creates an installer targeting a custom root directory (used by isolated unit tests).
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
        Some(dirs::home_dir()?.join(".config").join("opencode"))
    }

    fn resolve_target(&self) -> Option<PathBuf> {
        Some(self.resolve_root()?.join("plugins").join(PLUGIN_FILE_NAME))
    }
}

impl HookInstaller for OpenCodeHookInstaller {
    fn agent(&self) -> AgentKind {
        AgentKind::OpenCode
    }

    fn config_path(&self) -> Option<PathBuf> {
        self.resolve_target()
    }

    fn detect_dir(&self) -> bool {
        self.resolve_root().is_some_and(|p| p.is_dir())
    }

    fn status(&self, _current_exe: &Path, port: u16) -> HookStatus {
        let root = self.resolve_root();
        let target = root
            .as_deref()
            .map(|r| r.join("plugins").join(PLUGIN_FILE_NAME));
        inspect_dropped_file(root.as_deref(), target.as_deref(), port)
    }

    fn install(&self, _current_exe: &Path, port: u16) -> Result<(), AgentStatusError> {
        let root = self
            .resolve_root()
            .ok_or(AgentStatusError::HomeDirUnavailable)?;
        let target = root.join("plugins").join(PLUGIN_FILE_NAME);
        install_dropped_file(&root, &target, &render_opencode_plugin(port))
    }

    fn remove(&self) -> Result<(), AgentStatusError> {
        let target = self.resolve_target();
        remove_dropped_file(target.as_deref())
    }
}

fn render_opencode_plugin(port: u16) -> String {
    let header = js_fingerprint_line(port);
    format!(
        r#"{header}
const ENDPOINT = "http://127.0.0.1:{port}/agent/event?source=opencode&{WIN_NOTCH_HTTP_MARKER}";

const mapState = (event) => {{
  const type = event?.type;
  if (type === "session.status") {{
    const kind = event?.properties?.status?.type;
    if (kind === "busy" || kind === "retry") return "working";
    if (kind === "idle") return "done";
    return null;
  }}
  if (type === "session.idle") return "done";
  if (type === "session.error") return "error";
  if (type === "permission.updated" || type === "permission.asked") return "waiting";
  if (type === "permission.replied") return "working";
  return null;
}};

const report = (state, sessionId) => {{
  try {{
    fetch(ENDPOINT, {{
      method: "POST",
      headers: {{ "Content-Type": "application/json" }},
      body: JSON.stringify({{
        agent: "opencode",
        session_id: typeof sessionId === "string" && sessionId.trim() ? sessionId : "default",
        state,
      }}),
      signal: AbortSignal.timeout(200),
    }}).catch(() => {{}});
  }} catch {{}}
}};

export const WinNotchPlugin = async () => ({{
  event: async ({{ event }}) => {{
    const state = mapState(event);
    if (!state) return;
    const sessionId =
      event?.properties?.sessionID ??
      event?.properties?.session_id ??
      event?.sessionID ??
      event?.session_id ??
      "default";
    report(state, sessionId);
  }},
}});

export default WinNotchPlugin;
"#
    )
}
