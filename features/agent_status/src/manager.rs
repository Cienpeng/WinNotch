use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::model::{ActiveAgentView, AgentEvent, AgentKind, AgentState};

const MAX_SESSIONS: usize = 64;
const MAX_SESSION_ID_BYTES: usize = 128;
const MAX_SUMMARY_BYTES: usize = 256;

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
/// - `Working` and `Error` expire automatically after `stale_working_dur` (ghost-session guard).
/// - `Waiting` expires automatically after `2 * stale_working_dur` so abandoned approval prompts
///   cannot hijack the notch indefinitely.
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
        let session_id = truncate_utf8(event.session_id(), MAX_SESSION_ID_BYTES).to_owned();
        let key = (event.agent(), session_id);
        if event.state() == AgentState::Idle {
            self.sessions.remove(&key);
            self.prune_expired(now);
            return self.active_view(now);
        }

        self.prune_expired(now);
        if !self.sessions.contains_key(&key)
            && self.sessions.len() >= MAX_SESSIONS
            && let Some(evict_key) = self
                .sessions
                .iter()
                .min_by_key(|(_, entry)| (entry.state.priority(), entry.updated_at))
                .map(|(k, _)| k.clone())
        {
            self.sessions.remove(&evict_key);
        }

        let summary = event
            .summary()
            .map(|s| truncate_utf8(s, MAX_SUMMARY_BYTES).to_owned());
        self.sessions.insert(
            key,
            SessionEntry {
                state: event.state(),
                summary,
                updated_at: now,
            },
        );
        self.active_view(now)
    }

    /// Removes expired sessions across all states, returning `true` if any were removed.
    pub fn prune_expired(&mut self, now: Instant) -> bool {
        let before = self.sessions.len();
        let done_dur = self.done_display_dur;
        let stale_dur = self.stale_working_dur;
        let waiting_dur = stale_dur.saturating_mul(2);
        self.sessions.retain(|_, entry| {
            is_entry_alive(entry, now, done_dur, stale_dur, waiting_dur)
        });
        self.sessions.len() != before
    }

    /// Returns the highest-priority active session (breaking ties by most recent update).
    pub fn active_view(&self, now: Instant) -> Option<ActiveAgentView> {
        let done_dur = self.done_display_dur;
        let stale_dur = self.stale_working_dur;
        let waiting_dur = stale_dur.saturating_mul(2);
        self.sessions
            .iter()
            .filter(|(_, entry)| is_entry_alive(entry, now, done_dur, stale_dur, waiting_dur))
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

    /// Returns the earliest monotonic deadline when any tracked session expires.
    pub fn next_expiry(&self) -> Option<Instant> {
        let done_dur = self.done_display_dur;
        let stale_dur = self.stale_working_dur;
        let waiting_dur = stale_dur.saturating_mul(2);
        self.sessions
            .values()
            .filter_map(|entry| {
                ttl_for_state(entry.state, done_dur, stale_dur, waiting_dur)
                    .map(|ttl| entry.updated_at + ttl)
            })
            .min()
    }

    /// Removes all tracked sessions immediately (e.g. when monitoring is switched off).
    pub fn clear(&mut self) {
        self.sessions.clear();
    }
}

const fn ttl_for_state(
    state: AgentState,
    done_dur: Duration,
    stale_dur: Duration,
    waiting_dur: Duration,
) -> Option<Duration> {
    match state {
        AgentState::Done => Some(done_dur),
        AgentState::Working | AgentState::Error => Some(stale_dur),
        AgentState::Waiting => Some(waiting_dur),
        AgentState::Idle => None,
    }
}

fn is_entry_alive(
    entry: &SessionEntry,
    now: Instant,
    done_dur: Duration,
    stale_dur: Duration,
    waiting_dur: Duration,
) -> bool {
    ttl_for_state(entry.state, done_dur, stale_dur, waiting_dur)
        .is_some_and(|ttl| now.saturating_duration_since(entry.updated_at) < ttl)
}

fn truncate_utf8(input: &str, max_bytes: usize) -> &str {
    if input.len() <= max_bytes {
        return input;
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    &input[..end]
}

#[cfg(test)]
#[path = "../../../tests/agent_status/manager_tests.rs"]
mod tests;
