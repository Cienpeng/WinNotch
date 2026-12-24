use std::time::Instant;

use agent_status::AgentState;
use gpui_kit::{AsyncApp, Context, Task};
use pet::{PetAgentMood, PetStateMachine, PetViewState};
use win_platform::TelemetrySnapshot;

use super::NotchView;

/// Owns the `PetStateMachine` and its on-demand wake timer inside `NotchView`.
///
/// Guarantees zero background wakeups when the pet is disabled or hidden, and sparse
/// 3–6s blink timers (0 FPS while resting) during standby.
pub(super) struct PetNotchState {
    enabled: bool,
    visible: bool,
    music_playing: bool,
    machine: PetStateMachine,
    current: PetViewState,
    _timer_task: Option<Task<()>>,
}

impl PetNotchState {
    pub(super) fn new(enabled: bool) -> Self {
        let now = Instant::now();
        let mut machine = PetStateMachine::new(now);
        let tick = machine.advance(now);
        Self {
            enabled,
            visible: enabled,
            music_playing: false,
            machine,
            current: tick.state(),
            _timer_task: None,
        }
    }

    pub(super) fn current(&self) -> PetViewState {
        self.current
    }

    pub(super) fn sync_enabled_and_visibility(
        &mut self,
        enabled: bool,
        visible: bool,
        cx: &mut Context<NotchView>,
    ) {
        let changed = self.enabled != enabled || self.visible != visible;
        self.enabled = enabled;
        self.visible = visible;
        if !enabled || !visible {
            self._timer_task = None;
            return;
        }
        if changed || self._timer_task.is_none() {
            self.advance_and_schedule(cx);
        }
    }

    pub(super) fn trigger_pet(&mut self, cx: &mut Context<NotchView>) -> bool {
        if !self.enabled {
            return false;
        }
        let now = Instant::now();
        self.machine.trigger_pet(now);
        self.advance_and_schedule(cx)
    }

    pub(super) fn set_drag_active(&mut self, active: bool, cx: &mut Context<NotchView>) -> bool {
        if !self.enabled {
            return false;
        }
        let now = Instant::now();
        self.machine.set_drag_active(active, now);
        self.advance_and_schedule(cx)
    }

    pub(super) fn set_music_playing(&mut self, playing: bool, cx: &mut Context<NotchView>) -> bool {
        if self.music_playing == playing {
            return false;
        }
        self.music_playing = playing;
        let now = Instant::now();
        self.machine.set_music_playing(playing, now);
        if !self.enabled || !self.visible {
            return false;
        }
        self.advance_and_schedule(cx)
    }

    pub(super) fn set_agent_state(
        &mut self,
        state: Option<AgentState>,
        cx: &mut Context<NotchView>,
    ) -> bool {
        let mood = state.and_then(|s| match s {
            AgentState::Working => Some(PetAgentMood::Working),
            AgentState::Waiting => Some(PetAgentMood::Waiting),
            AgentState::Done => Some(PetAgentMood::Done),
            AgentState::Error => Some(PetAgentMood::Error),
            AgentState::Idle => None,
        });
        let now = Instant::now();
        self.machine.set_agent_mood(mood, now);
        if !self.enabled || !self.visible {
            return false;
        }
        self.advance_and_schedule(cx)
    }

    pub(super) fn set_telemetry(
        &mut self,
        snapshot: TelemetrySnapshot,
        cx: &mut Context<NotchView>,
    ) -> bool {
        let now = Instant::now();
        self.machine.set_telemetry(
            snapshot.cpu_percent,
            snapshot.mem_percent,
            snapshot.gpu_percent,
            snapshot.idle_secs,
            now,
        );
        if !self.enabled || !self.visible {
            return false;
        }
        self.advance_and_schedule(cx)
    }

    pub(super) fn on_timer_tick(&mut self, cx: &mut Context<NotchView>) -> bool {
        self._timer_task = None;
        if !self.enabled || !self.visible {
            return false;
        }
        self.advance_and_schedule(cx)
    }

    fn advance_and_schedule(&mut self, cx: &mut Context<NotchView>) -> bool {
        let now = Instant::now();
        let tick = self.machine.advance(now);
        let changed = tick.state() != self.current;
        self.current = tick.state();
        self._timer_task = tick.next_wake().map(|delay| {
            cx.spawn(async move |this, cx: &mut AsyncApp| {
                cx.background_executor().timer(delay).await;
                let _ = this.update(cx, |view, cx| {
                    if view.pet_timer_tick(cx) {
                        cx.notify();
                    }
                });
            })
        });
        changed
    }
}
