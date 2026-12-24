use std::time::Instant;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Supported local AI coding agent tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentKind {
    Antigravity,
    #[serde(alias = "claude", alias = "claude_code")]
    ClaudeCode,
    Codex,
    #[serde(alias = "open-code", alias = "open_code")]
    OpenCode,
    Pi,
    #[serde(alias = "omp", alias = "oh-my-pi", alias = "oh_my_pi")]
    OhMyPi,
    Hermes,
}

impl AgentKind {
    /// All supported agents in display order.
    pub const ALL: [Self; 7] = [
        Self::Antigravity,
        Self::ClaudeCode,
        Self::Codex,
        Self::OpenCode,
        Self::Pi,
        Self::OhMyPi,
        Self::Hermes,
    ];

    /// Parses an agent identifier from query parameters, JSON payloads, or CLI arguments.
    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "antigravity" | "gemini" => Some(Self::Antigravity),
            "claude" | "claudecode" | "claude-code" | "claude_code" => Some(Self::ClaudeCode),
            "codex" => Some(Self::Codex),
            "opencode" | "open-code" | "open_code" => Some(Self::OpenCode),
            "pi" => Some(Self::Pi),
            "omp" | "ohmypi" | "oh-my-pi" | "oh_my_pi" => Some(Self::OhMyPi),
            "hermes" => Some(Self::Hermes),
            _ => None,
        }
    }

    /// Returns the canonical wire identifier used in hook URLs and CLI flags.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Antigravity => "antigravity",
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Pi => "pi",
            Self::OhMyPi => "omp",
            Self::Hermes => "hermes",
        }
    }

    /// Returns the concise display name shown in the notch and settings center.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Antigravity => "Antigravity",
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::OpenCode => "OpenCode",
            Self::Pi => "Pi",
            Self::OhMyPi => "Oh My Pi",
            Self::Hermes => "Hermes",
        }
    }

    /// Returns the shortest label suited for the compact top notch.
    pub const fn notch_name(self) -> &'static str {
        match self {
            Self::Antigravity => "Antigravity",
            Self::ClaudeCode => "Claude",
            Self::Codex => "Codex",
            Self::OpenCode => "OpenCode",
            Self::Pi => "Pi",
            Self::OhMyPi => "Oh My Pi",
            Self::Hermes => "Hermes",
        }
    }
}

/// Lifecycle state reported by an agent hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentState {
    Working,
    Waiting,
    Done,
    Error,
    Idle,
}

impl AgentState {
    /// Parses a state identifier from query parameters, JSON payloads, or CLI arguments.
    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "working" | "running" | "busy" => Some(Self::Working),
            "waiting" | "approval" | "permission" | "blocked" => Some(Self::Waiting),
            "done" | "completed" | "complete" | "stopped" | "finished" => Some(Self::Done),
            "error" | "failed" | "failure" => Some(Self::Error),
            "idle" | "interrupt" | "interrupted" | "clear" => Some(Self::Idle),
            _ => None,
        }
    }

    /// Returns the canonical lowercase wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Waiting => "waiting",
            Self::Done => "done",
            Self::Error => "error",
            Self::Idle => "idle",
        }
    }

    /// Returns the concise Chinese label displayed in the top notch.
    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Working => "工作中",
            Self::Waiting => "等待审批",
            Self::Done => "已完成",
            Self::Error => "报错",
            Self::Idle => "待机",
        }
    }

    /// Returns the arbitration priority (`Waiting > Error > Working > Done > Idle`).
    pub const fn priority(self) -> u8 {
        match self {
            Self::Waiting => 4,
            Self::Error => 3,
            Self::Working => 2,
            Self::Done => 1,
            Self::Idle => 0,
        }
    }
}

/// Incoming status event parsed by [`crate::AgentServer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentEvent {
    agent: AgentKind,
    state: AgentState,
    session_id: String,
    summary: Option<String>,
}

impl AgentEvent {
    /// Creates a new [`AgentEvent`] normalizing an empty `session_id` to `"default"`.
    pub fn new(
        agent: AgentKind,
        state: AgentState,
        session_id: Option<String>,
        summary: Option<String>,
    ) -> Self {
        let normalized_session = session_id
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "default".to_owned());
        let normalized_summary = summary
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        Self {
            agent,
            state,
            session_id: normalized_session,
            summary: normalized_summary,
        }
    }

    /// Returns the reporting agent tool.
    pub const fn agent(&self) -> AgentKind {
        self.agent
    }

    /// Returns the reported lifecycle state.
    pub const fn state(&self) -> AgentState {
        self.state
    }

    /// Returns the normalized session identifier.
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Returns the optional human-readable summary snippet.
    pub fn summary(&self) -> Option<&str> {
        self.summary.as_deref()
    }
}

/// Winning active agent snapshot exposed to the top notch and desktop pet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveAgentView {
    agent: AgentKind,
    state: AgentState,
    session_id: String,
    summary: Option<String>,
    updated_at: Instant,
}

impl ActiveAgentView {
    /// Creates a snapshot representing the highest-priority active session.
    pub fn new(
        agent: AgentKind,
        state: AgentState,
        session_id: String,
        summary: Option<String>,
        updated_at: Instant,
    ) -> Self {
        Self {
            agent,
            state,
            session_id,
            summary,
            updated_at,
        }
    }

    /// Returns the winning agent kind.
    pub const fn agent(&self) -> AgentKind {
        self.agent
    }

    /// Returns the winning agent state.
    pub const fn state(&self) -> AgentState {
        self.state
    }

    /// Returns the winning session ID.
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Returns the optional summary text.
    pub fn summary(&self) -> Option<&str> {
        self.summary.as_deref()
    }

    /// Returns the monotonic timestamp of the latest event for this session.
    pub const fn updated_at(&self) -> Instant {
        self.updated_at
    }

    /// Returns the compact notch label, e.g. `"Codex · 等待审批"`.
    pub fn notch_label(&self) -> String {
        format!(
            "{} · {}",
            self.agent.notch_name(),
            self.state.display_label()
        )
    }
}

/// Errors returned by the local agent receiver and safe hook installer.
#[derive(Debug, Error)]
pub enum AgentStatusError {
    #[error("无法绑定本地监听端口 127.0.0.1:{port}: {reason}")]
    BindFailed { port: u16, reason: String },
    #[error("未检测到目标配置目录: {0}")]
    DirNotFound(String),
    #[error("无法确定用户主目录")]
    HomeDirUnavailable,
    #[error("配置文件 JSON 格式异常，已中止写入以防覆盖: {0}")]
    InvalidJson(String),
    #[error("配置文件 hooks 节点结构非预期，已中止修改: {0}")]
    UnexpectedSchema(String),
    #[error("目标文件已存在且非 WinNotch 创建，已中止操作以防覆盖或误删: {0}")]
    UnownedFileExists(String),
    #[error("读写配置文件失败: {0}")]
    Io(String),
}
