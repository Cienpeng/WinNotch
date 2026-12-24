use serde::{Deserialize, Deserializer, Serialize};

/// Default loopback TCP port for the local Agent status receiver.
pub const DEFAULT_AGENT_PORT: u16 = 27182;

/// Default display duration (seconds) before a `Done` agent status clears automatically.
pub const DEFAULT_AGENT_DONE_DISPLAY_SECS: u64 = 15;

/// Default timeout (seconds) before a silent `Working` agent session is purged as stale.
pub const DEFAULT_AGENT_STALE_WORKING_SECS: u64 = 300;

const fn default_port() -> u16 {
    DEFAULT_AGENT_PORT
}

const fn default_done_display_secs() -> u64 {
    DEFAULT_AGENT_DONE_DISPLAY_SECS
}

const fn default_stale_working_secs() -> u64 {
    DEFAULT_AGENT_STALE_WORKING_SECS
}

fn deserialize_port<'de, D>(deserializer: D) -> Result<u16, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = u16::deserialize(deserializer)?;
    Ok(if raw == 0 { DEFAULT_AGENT_PORT } else { raw })
}

fn deserialize_nonzero_secs<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = u64::deserialize(deserializer)?;
    Ok(raw.max(1))
}

/// Local Agent status monitoring configuration persisted under `[agent]` in `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentStatusConfig {
    #[serde(default = "default_port", deserialize_with = "deserialize_port")]
    port: u16,
    #[serde(
        default = "default_done_display_secs",
        deserialize_with = "deserialize_nonzero_secs"
    )]
    done_display_secs: u64,
    #[serde(
        default = "default_stale_working_secs",
        deserialize_with = "deserialize_nonzero_secs"
    )]
    stale_working_secs: u64,
}

impl Default for AgentStatusConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentStatusConfig {
    /// Creates an [`AgentStatusConfig`] with default port and decay timers.
    pub const fn new() -> Self {
        Self {
            port: DEFAULT_AGENT_PORT,
            done_display_secs: DEFAULT_AGENT_DONE_DISPLAY_SECS,
            stale_working_secs: DEFAULT_AGENT_STALE_WORKING_SECS,
        }
    }

    /// Returns the loopback TCP port bound by the local event receiver.
    pub const fn port(&self) -> u16 {
        self.port
    }

    /// Returns how long a `Done` notification stays visible before clearing (seconds).
    pub const fn done_display_secs(&self) -> u64 {
        self.done_display_secs
    }

    /// Returns how long a silent `Working` session stays alive before stale cleanup (seconds).
    pub const fn stale_working_secs(&self) -> u64 {
        self.stale_working_secs
    }

    /// Updates the loopback port (`0` falls back to [`DEFAULT_AGENT_PORT`]).
    /// Returns `true` if the effective value changed.
    pub fn set_port(&mut self, port: u16) -> bool {
        let next = if port == 0 { DEFAULT_AGENT_PORT } else { port };
        if self.port == next {
            return false;
        }
        self.port = next;
        true
    }

    /// Updates the `Done` auto-clear duration (minimum `1` second).
    /// Returns `true` if the effective value changed.
    pub fn set_done_display_secs(&mut self, secs: u64) -> bool {
        let next = secs.max(1);
        if self.done_display_secs == next {
            return false;
        }
        self.done_display_secs = next;
        true
    }

    /// Updates the stale `Working` auto-cleanup timeout (minimum `1` second).
    /// Returns `true` if the effective value changed.
    pub fn set_stale_working_secs(&mut self, secs: u64) -> bool {
        let next = secs.max(1);
        if self.stale_working_secs == next {
            return false;
        }
        self.stale_working_secs = next;
        true
    }

    /// Returns a copy with `port` replaced.
    pub fn with_port(mut self, port: u16) -> Self {
        self.set_port(port);
        self
    }

    /// Returns a copy with `done_display_secs` replaced.
    pub fn with_done_display_secs(mut self, secs: u64) -> Self {
        self.set_done_display_secs(secs);
        self
    }

    /// Returns a copy with `stale_working_secs` replaced.
    pub fn with_stale_working_secs(mut self, secs: u64) -> Self {
        self.set_stale_working_secs(secs);
        self
    }
}
