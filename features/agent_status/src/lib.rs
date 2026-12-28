pub mod hooks;
mod manager;
mod model;
mod server;

pub use hooks::{
    AgentHookInfo, HookActionReport, HookInstaller, HookStatus, WIN_NOTCH_CLI_FLAG,
    WIN_NOTCH_FILE_MARKER, WIN_NOTCH_HTTP_MARKER, build_hook_event_payload, inspect_all_hooks,
    inspect_hook, install_all_hooks, install_hook, parse_hook_stdin_metadata, remove_all_hooks,
    remove_hook,
};
pub use manager::AgentStatusManager;
pub use model::{ActiveAgentView, AgentEvent, AgentKind, AgentState, AgentStatusError};
pub use server::{AgentServer, DEFAULT_AGENT_PORT};
