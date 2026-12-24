use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::model::{ActiveAgentView, AgentEvent, AgentKind, AgentState};

#[derive(Debug, Clone)]
struct SessionEntry {
    state: AgentState,
    summary: Option<String>,
    updated_at: Instant,
}

/// Multi-session status arbiter with priority ordering and automatic decay timers.
///
/// Priority: `Waiting > Error > Working > Done`.
/// - `Done` expires automatically after `done_display_dur`.
/// - `Working` expires automatically after `stale_working_dur` (ghost-session guard).
/// - `Idle` removes the reporting session immediately.
pub struct AgentStatusManager {
    sessions: HashMap<(AgentKind, String), SessionEntry>,
    done_display_dur: Duration,
    stale_working_dur: Duration,
}

impl AgentStatusManager {
    /// Creates a new manager with configured `Done` display and stale `Working` timeouts.
    pub fn new(done_display_secs: u64, stale_working_secs: u64) -> Self {
        Self {
            sessions: HashMap::new(),
            done_display_dur: Duration::from_secs(done_display_secs.max(1)),
            stale_working_dur: Duration::from_secs(stale_working_secs.max(1)),
        }
    }

    /// Updates automatic decay durations without discarding active sessions.
    pub fn update_timeouts(&mut self, done_display_secs: u64, stale_working_secs: u64) {
        self.done_display_dur = Duration::from_secs(done_display_secs.max(1));
        self.stale_working_dur = Duration::from_secs(stale_working_secs.max(1));
    }

    /// Applies an incoming [`AgentEvent`], prunes expired sessions, and returns the winning view.
    pub fn apply_event(&mut self, event: AgentEvent, now: Instant) -> Option<ActiveAgentView> {
        let key = (event.agent(), event.session_id().to_owned());
        if event.state() == AgentState::Idle {
            self.sessions.remove(&key);
        } else {
            self.sessions.insert(
                key,
                SessionEntry {
                    state: event.state(),
                    summary: event.summary().map(str::to_owned),
                    updated_at: now,
                },
            );
        }
        self.prune_expired(now);
        self.active_view(now)
    }

    /// Removes expired `Done` and stale `Working` sessions, returning `true` if any were removed.
    pub fn prune_expired(&mut self, now: Instant) -> bool {
        let before = self.sessions.len();
        let done_dur = self.done_display_dur;
        let stale_dur = self.stale_working_dur;
        self.sessions.retain(|_, entry| match entry.state {
            AgentState::Done => now.saturating_duration_since(entry.updated_at) < done_dur,
            AgentState::Working => now.saturating_duration_since(entry.updated_at) < stale_dur,
            AgentState::Waiting | AgentState::Error => true,
            AgentState::Idle => false,
        });
        self.sessions.len() != before
    }

    /// Returns the highest-priority active session (breaking ties by most recent update).
    pub fn active_view(&self, now: Instant) -> Option<ActiveAgentView> {
        let done_dur = self.done_display_dur;
        let stale_dur = self.stale_working_dur;
        self.sessions
            .iter()
            .filter(|(_, entry)| match entry.state {
                AgentState::Done => now.saturating_duration_since(entry.updated_at) < done_dur,
                AgentState::Working => now.saturating_duration_since(entry.updated_at) < stale_dur,
                AgentState::Waiting | AgentState::Error => true,
                AgentState::Idle => false,
            })
            .max_by_key(|(_, entry)| (entry.state.priority(), entry.updated_at))
            .map(|((agent, session_id), entry)| {
                ActiveAgentView::new(
                    *agent,
                    entry.state,
                    session_id.clone(),
                    entry.summary.clone(),
                    entry.updated_at,
                )
            })
    }

    /// Dismisses the currently winning active session and returns the next winning session, if any.
    pub fn dismiss_active(&mut self, now: Instant) -> Option<ActiveAgentView> {
        self.prune_expired(now);
        if let Some(current) = self.active_view(now) {
            self.sessions
                .remove(&(current.agent(), current.session_id().to_owned()));
        }
        self.active_view(now)
    }

    /// Returns the earliest monotonic deadline when a `Done` or `Working` session expires.
    pub fn next_expiry(&self) -> Option<Instant> {
        let done_dur = self.done_display_dur;
        let stale_dur = self.stale_working_dur;
        self.sessions
            .values()
            .filter_map(|entry| match entry.state {
                AgentState::Done => Some(entry.updated_at + done_dur),
                AgentState::Working => Some(entry.updated_at + stale_dur),
                AgentState::Waiting | AgentState::Error | AgentState::Idle => None,
            })
            .min()
    }

    /// Removes all tracked sessions immediately (e.g. when monitoring is switched off).
    pub fn clear(&mut self) {
        self.sessions.clear();
    }
}

#[cfg(test)]
#[path = "../../../tests/agent_status/manager_tests.rs"]
mod tests;
