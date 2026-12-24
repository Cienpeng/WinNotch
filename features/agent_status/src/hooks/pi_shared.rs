use std::path::{Path, PathBuf};

use crate::model::{AgentKind, AgentStatusError};

use super::file_drop::{
    inspect_dropped_file, install_dropped_file, js_fingerprint_line, remove_dropped_file,
};
use super::{HookInstaller, HookStatus, WIN_NOTCH_HTTP_MARKER};

const EXTENSION_FILE_NAME: &str = "winnotch.ts";
const OMP_DIR_ENV: &str = "PI_CODING_AGENT_DIR";

/// Shared lightweight TS extension installer for Pi and Oh My Pi.
pub struct PiExtensionInstaller {
    agent: AgentKind,
    paths_override: Option<(PathBuf, PathBuf)>,
}

impl PiExtensionInstaller {
    /// Creates an installer for Pi (`~/.pi/agent/extensions/winnotch.ts`).
    pub const fn new_pi() -> Self {
        Self {
            agent: AgentKind::Pi,
            paths_override: None,
        }
    }

    /// Creates an installer for Oh My Pi (`$PI_CODING_AGENT_DIR/extensions/winnotch.ts`
    /// or default `~/.omp/agent/extensions/winnotch.ts`).
    pub const fn new_oh_my_pi() -> Self {
        Self {
            agent: AgentKind::OhMyPi,
            paths_override: None,
        }
    }

    /// Creates an installer targeting custom root and file paths (used by isolated unit tests).
    #[cfg(test)]
    pub(super) fn with_paths(agent: AgentKind, root_dir: PathBuf, target_path: PathBuf) -> Self {
        Self {
            agent,
            paths_override: Some((root_dir, target_path)),
        }
    }

    fn resolve_paths(&self) -> Option<(PathBuf, PathBuf)> {
        if let Some((root, target)) = &self.paths_override {
            return Some((root.clone(), target.clone()));
        }
        match self.agent {
            AgentKind::Pi => {
                let root = dirs::home_dir()?.join(".pi");
                let target = root
                    .join("agent")
                    .join("extensions")
                    .join(EXTENSION_FILE_NAME);
                Some((root, target))
            }
            AgentKind::OhMyPi => {
                if let Some(env_dir) = std::env::var_os(OMP_DIR_ENV)
                    && let Some(text) = env_dir.to_str()
                {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        let root = PathBuf::from(trimmed);
                        let target = root.join("extensions").join(EXTENSION_FILE_NAME);
                        return Some((root, target));
                    }
                }
                let root = dirs::home_dir()?.join(".omp");
                let target = root
                    .join("agent")
                    .join("extensions")
                    .join(EXTENSION_FILE_NAME);
                Some((root, target))
            }
            _ => None,
        }
    }
}

impl HookInstaller for PiExtensionInstaller {
    fn agent(&self) -> AgentKind {
        self.agent
    }

    fn config_path(&self) -> Option<PathBuf> {
        self.resolve_paths().map(|(_, target)| target)
    }

    fn detect_dir(&self) -> bool {
        self.resolve_paths().is_some_and(|(root, _)| root.is_dir())
    }

    fn status(&self, _current_exe: &Path, port: u16) -> HookStatus {
        let paths = self.resolve_paths();
        let (root, target) = match &paths {
            Some((r, t)) => (Some(r.as_path()), Some(t.as_path())),
            None => (None, None),
        };
        inspect_dropped_file(root, target, port)
    }

    fn install(&self, _current_exe: &Path, port: u16) -> Result<(), AgentStatusError> {
        let (root, target) = self
            .resolve_paths()
            .ok_or(AgentStatusError::HomeDirUnavailable)?;
        let script = render_pi_extension(self.agent.as_str(), port);
        install_dropped_file(&root, &target, &script)
    }

    fn remove(&self) -> Result<(), AgentStatusError> {
        let target = self.config_path();
        remove_dropped_file(target.as_deref())
    }
}

fn render_pi_extension(agent_source: &str, port: u16) -> String {
    let header = js_fingerprint_line(port);
    format!(
        r#"{header}
const ENDPOINT = "http://127.0.0.1:{port}/agent/event?source={agent_source}&{WIN_NOTCH_HTTP_MARKER}";

const report = (state: string, sessionId: unknown) => {{
  try {{
    fetch(ENDPOINT, {{
      method: "POST",
      headers: {{ "Content-Type": "application/json" }},
      body: JSON.stringify({{
        agent: "{agent_source}",
        session_id: typeof sessionId === "string" && sessionId.trim() ? sessionId : "default",
        state,
      }}),
      signal: AbortSignal.timeout(200),
    }}).catch(() => {{}});
  }} catch {{}}
}};

const resolveSessionId = (event: any, ctx: any) =>
  ctx?.session?.id ?? ctx?.sessionId ?? event?.sessionId ?? event?.session_id ?? "default";

export default function (pi: any) {{
  const wire = (eventName: string, state: string) => {{
    pi.on(eventName, (event: any, ctx: any) => {{
      report(state, resolveSessionId(event, ctx));
    }});
  }};

  wire("before_agent_start", "working");
  wire("tool_execution_start", "working");
  wire("ui_prompt_start", "waiting");
  wire("ui_prompt_end", "working");
  wire("turn_end", "done");
  wire("session_shutdown", "idle");
}}
"#
    )
}
