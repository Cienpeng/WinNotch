use std::time::{Duration, Instant};

use crate::skins::PetPose;

/// Duration of P1 transient petting reaction (~2.0s).
pub const INTERACTION_DURATION: Duration = Duration::from_millis(2000);
/// Brief decay duration after a file drag leaves or drops onto the notch (~1.6s).
pub const DRAG_DECAY_DURATION: Duration = Duration::from_millis(1600);
/// CPU threshold triggering P3 overload reaction.
pub const CPU_OVERLOAD_THRESHOLD: u8 = 80;
/// Memory threshold triggering P3 overload reaction.
pub const MEM_OVERLOAD_THRESHOLD: u8 = 85;
/// GPU threshold triggering P3 overload reaction.
pub const GPU_OVERLOAD_THRESHOLD: u8 = 85;
/// Input inactivity duration (4 minutes) triggering P4 sleep animation.
pub const SLEEP_IDLE_SECS: u64 = 240;
/// Minimum interval between random idle micro-animations (3s).
pub const IDLE_BLINK_MIN_MS: u64 = 3000;
/// Maximum interval between random idle micro-animations (6s).
pub const IDLE_BLINK_MAX_MS: u64 = 6000;
/// Duration of an idle blink or ahoge sway micro-animation.
pub const IDLE_BLINK_DURATION: Duration = Duration::from_millis(180);
/// P2 media rhythm cadence (5 FPS; strictly avoids 60 FPS spin).
pub const MUSIC_FRAME_INTERVAL: Duration = Duration::from_millis(200);
/// P1 transient interaction frame cadence.
const INTERACTION_FRAME_INTERVAL: Duration = Duration::from_millis(320);
/// P3 overload sweat frame cadence.
const OVERLOAD_FRAME_INTERVAL: Duration = Duration::from_millis(280);
/// Low-frequency focused cadence (~1.1 FPS) when an AI agent is actively working.
pub const AGENT_WORKING_FRAME_INTERVAL: Duration = Duration::from_millis(900);
/// P4 sleep Zzz breathing cadence.
const SLEEP_FRAME_INTERVAL: Duration = Duration::from_millis(900);

/// Decoupled agent lifecycle signal consumed by [`PetStateMachine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetAgentMood {
    Working,
    Waiting,
    Done,
    Error,
}

/// Resolved visual frame produced by [`PetStateMachine::advance`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetViewState {
    pose: PetPose,
    frame: usize,
}

impl PetViewState {
    /// Creates a new [`PetViewState`].
    pub const fn new(pose: PetPose, frame: usize) -> Self {
        Self { pose, frame }
    }

    /// Returns the active semantic pose.
    pub const fn pose(&self) -> PetPose {
        self.pose
    }

    /// Returns the active frame index within `pose`.
    pub const fn frame(&self) -> usize {
        self.frame
    }
}

/// Output of advancing the state machine: current frame plus exact wake delay for on-demand timers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetTick {
    state: PetViewState,
    next_wake: Option<Duration>,
}

impl PetTick {
    /// Returns the pose and frame index to render.
    pub const fn state(&self) -> PetViewState {
        self.state
    }

    /// Returns how long the UI should sleep before the next state/frame change.
    pub const fn next_wake(&self) -> Option<Duration> {
        self.next_wake
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InteractionKind {
    Happy,
    Drag,
    AgentWaiting,
    AgentDone,
}

/// Pure 4-tier priority state machine for the desktop pet.
///
/// Priority order (highest interrupts lower and falls back automatically):
/// 1. P1 transient interaction (click pet = Happy, file drag near blackhole = Drag)
/// 2. P2 active media playback rhythm (~5 FPS)
/// 3. P3 system overload (`cpu >= 80% || mem >= 85% || gpu >= 85%`)
/// 4. P4 idle (0 FPS resting, brief 180ms blink/ahoge sway every 3–6s) or sleep (`idle >= 4m`)
pub struct PetStateMachine {
    // P1 transient interaction
    interaction: Option<InteractionKind>,
    drag_held: bool,
    interaction_until: Option<Instant>,
    interaction_started: Option<Instant>,
    // P2 media playback
    music_playing: bool,
    music_started: Option<Instant>,
    // Agent status linkage (P1 alert on Waiting/Done, low-freq focus on Working, P3 alert on Error)
    agent_mood: Option<PetAgentMood>,
    agent_started: Option<Instant>,
    // P3 + P4 telemetry
    cpu_percent: u8,
    mem_percent: u8,
    gpu_percent: Option<u8>,
    idle_secs: u64,
    overload_started: Option<Instant>,
    sleep_started: Option<Instant>,
    // P4 idle micro-animation scheduling (0 FPS while resting)
    next_idle_glitch_at: Instant,
    idle_glitch_until: Option<Instant>,
    idle_glitch_frame: usize,
    rng_state: u64,
}

impl PetStateMachine {
    /// Creates a new state machine starting in resting [`PetPose::Idle`].
    pub fn new(now: Instant) -> Self {
        let mut machine = Self {
            interaction: None,
            drag_held: false,
            interaction_until: None,
            interaction_started: None,
            music_playing: false,
            music_started: None,
            agent_mood: None,
            agent_started: None,
            cpu_percent: 0,
            mem_percent: 0,
            gpu_percent: None,
            idle_secs: 0,
            overload_started: None,
            sleep_started: None,
            next_idle_glitch_at: now,
            idle_glitch_until: None,
            idle_glitch_frame: 2,
            rng_state: 0x9E37_79B9_7F4A_7C15,
        };
        machine.schedule_next_idle_glitch(now);
        machine
    }

    /// Triggers P1 petting reaction (happy crescent eyes + hearts) for ~2.0 seconds.
    pub fn trigger_pet(&mut self, now: Instant) {
        self.drag_held = false;
        self.interaction = Some(InteractionKind::Happy);
        self.interaction_started = Some(now);
        self.interaction_until = Some(now + INTERACTION_DURATION);
    }

    /// Updates P1 file-drag proximity reaction. While `active` is `true`, stays in Drag pose;
    /// once released, holds briefly (~1.6s) before falling back to lower priority states.
    pub fn set_drag_active(&mut self, active: bool, now: Instant) {
        if active {
            if !self.drag_held {
                self.interaction_started = Some(now);
            }
            self.drag_held = true;
            self.interaction = Some(InteractionKind::Drag);
            self.interaction_until = None;
        } else if self.drag_held {
            self.drag_held = false;
            self.interaction = Some(InteractionKind::Drag);
            self.interaction_until = Some(now + DRAG_DECAY_DURATION);
        }
    }

    /// Updates P2 media playback state.
    pub fn set_music_playing(&mut self, playing: bool, now: Instant) {
        if self.music_playing == playing {
            return;
        }
        self.music_playing = playing;
        self.music_started = playing.then_some(now);
    }

    /// Updates agent monitoring linkage.
    ///
    /// Transitioning into [`PetAgentMood::Waiting`] or [`PetAgentMood::Done`] triggers a one-shot
    /// P1 transient reaction (~2.0s) to catch attention; [`PetAgentMood::Working`] shows a calm
    /// low-frequency focused cadence (~1.1 FPS, never 60 FPS).
    pub fn set_agent_mood(&mut self, mood: Option<PetAgentMood>, now: Instant) {
        if self.agent_mood == mood {
            return;
        }
        self.agent_mood = mood;
        self.agent_started = mood.map(|_| now);
        match mood {
            Some(PetAgentMood::Waiting) if !self.drag_held => {
                self.interaction = Some(InteractionKind::AgentWaiting);
                self.interaction_started = Some(now);
                self.interaction_until = Some(now + INTERACTION_DURATION);
            }
            Some(PetAgentMood::Done) if !self.drag_held => {
                self.interaction = Some(InteractionKind::AgentDone);
                self.interaction_started = Some(now);
                self.interaction_until = Some(now + INTERACTION_DURATION);
            }
            _ => {}
        }
    }

    /// Updates P3 overload and P4 sleep signals from lightweight system telemetry.
    pub fn set_telemetry(
        &mut self,
        cpu_percent: u8,
        mem_percent: u8,
        gpu_percent: Option<u8>,
        idle_secs: u64,
        now: Instant,
    ) {
        self.cpu_percent = cpu_percent;
        self.mem_percent = mem_percent;
        self.gpu_percent = gpu_percent;
        self.idle_secs = idle_secs;

        let overloaded = self.is_overloaded();
        if overloaded && self.overload_started.is_none() {
            self.overload_started = Some(now);
        } else if !overloaded {
            self.overload_started = None;
        }

        let sleeping = self.is_sleeping();
        if sleeping && self.sleep_started.is_none() {
            self.sleep_started = Some(now);
        } else if !sleeping {
            self.sleep_started = None;
        }
    }

    /// Advances timers, resolves the highest-priority active pose/frame, and returns the next wake delay.
    pub fn advance(&mut self, now: Instant) -> PetTick {
        // Expire transient P1 interaction once timeout elapses (unless drag is actively held).
        if !self.drag_held
            && let Some(until) = self.interaction_until
            && now >= until
        {
            self.interaction = None;
            self.interaction_until = None;
            self.interaction_started = None;
        }

        // P1: Transient interaction (highest priority)
        if let Some(kind) = self.interaction {
            let pose = match kind {
                InteractionKind::Happy | InteractionKind::AgentDone => PetPose::Happy,
                InteractionKind::Drag | InteractionKind::AgentWaiting => PetPose::Drag,
            };
            let started = self.interaction_started.unwrap_or(now);
            let elapsed = now.saturating_duration_since(started);
            let frame = frame_index(elapsed, INTERACTION_FRAME_INTERVAL, 2);
            let mut wake = time_until_next_frame(elapsed, INTERACTION_FRAME_INTERVAL);
            if let Some(until) = self.interaction_until {
                let remaining = until.saturating_duration_since(now);
                wake = wake.min(remaining);
            }
            return PetTick {
                state: PetViewState::new(pose, frame),
                next_wake: Some(wake.max(Duration::from_millis(16))),
            };
        }

        // P2: Active music playback rhythm (4–6 FPS)
        if self.music_playing {
            let started = self.music_started.unwrap_or(now);
            let elapsed = now.saturating_duration_since(started);
            let frame = frame_index(elapsed, MUSIC_FRAME_INTERVAL, 2);
            let wake = time_until_next_frame(elapsed, MUSIC_FRAME_INTERVAL);
            return PetTick {
                state: PetViewState::new(PetPose::Music, frame),
                next_wake: Some(wake.max(Duration::from_millis(16))),
            };
        }

        // Agent Error: low-cost overload alert pose
        if self.agent_mood == Some(PetAgentMood::Error) {
            let started = self.agent_started.unwrap_or(now);
            let elapsed = now.saturating_duration_since(started);
            let frame = frame_index(elapsed, OVERLOAD_FRAME_INTERVAL, 2);
            let wake = time_until_next_frame(elapsed, OVERLOAD_FRAME_INTERVAL);
            return PetTick {
                state: PetViewState::new(PetPose::Overload, frame),
                next_wake: Some(wake.max(Duration::from_millis(16))),
            };
        }

        // Agent Working: calm low-frequency focused cadence (~1.1 FPS)
        if self.agent_mood == Some(PetAgentMood::Working) {
            let started = self.agent_started.unwrap_or(now);
            let elapsed = now.saturating_duration_since(started);
            let frame = frame_index(elapsed, AGENT_WORKING_FRAME_INTERVAL, 2);
            let wake = time_until_next_frame(elapsed, AGENT_WORKING_FRAME_INTERVAL);
            return PetTick {
                state: PetViewState::new(PetPose::Idle, frame),
                next_wake: Some(wake.max(Duration::from_millis(16))),
            };
        }

        // P3: System overload
        if self.is_overloaded() {
            let started = self.overload_started.unwrap_or(now);
            let elapsed = now.saturating_duration_since(started);
            let frame = frame_index(elapsed, OVERLOAD_FRAME_INTERVAL, 2);
            let wake = time_until_next_frame(elapsed, OVERLOAD_FRAME_INTERVAL);
            return PetTick {
                state: PetViewState::new(PetPose::Overload, frame),
                next_wake: Some(wake.max(Duration::from_millis(16))),
            };
        }

        // P4a: Long inactivity sleep state
        if self.is_sleeping() {
            let started = self.sleep_started.unwrap_or(now);
            let elapsed = now.saturating_duration_since(started);
            let frame = frame_index(elapsed, SLEEP_FRAME_INTERVAL, 2);
            let wake = time_until_next_frame(elapsed, SLEEP_FRAME_INTERVAL);
            return PetTick {
                state: PetViewState::new(PetPose::Sleep, frame),
                next_wake: Some(wake.max(Duration::from_millis(16))),
            };
        }

        // P4b: Resting idle (0 FPS between sparse 3–6s blink/ahoge micro-animations)
        if let Some(until) = self.idle_glitch_until {
            if now < until {
                return PetTick {
                    state: PetViewState::new(PetPose::Idle, self.idle_glitch_frame),
                    next_wake: Some(
                        until
                            .saturating_duration_since(now)
                            .max(Duration::from_millis(16)),
                    ),
                };
            }
            self.idle_glitch_until = None;
            self.schedule_next_idle_glitch(now);
        } else if now >= self.next_idle_glitch_at {
            self.idle_glitch_frame = if (self.next_rand() & 1) == 0 { 2 } else { 1 };
            let until = now + IDLE_BLINK_DURATION;
            self.idle_glitch_until = Some(until);
            return PetTick {
                state: PetViewState::new(PetPose::Idle, self.idle_glitch_frame),
                next_wake: Some(IDLE_BLINK_DURATION),
            };
        }

        let wake = self.next_idle_glitch_at.saturating_duration_since(now);
        PetTick {
            state: PetViewState::new(PetPose::Idle, 0),
            next_wake: Some(wake.max(Duration::from_millis(100))),
        }
    }

    const fn is_overloaded(&self) -> bool {
        self.cpu_percent >= CPU_OVERLOAD_THRESHOLD
            || self.mem_percent >= MEM_OVERLOAD_THRESHOLD
            || matches!(self.gpu_percent, Some(g) if g >= GPU_OVERLOAD_THRESHOLD)
    }

    const fn is_sleeping(&self) -> bool {
        self.idle_secs >= SLEEP_IDLE_SECS
    }

    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        x
    }

    fn schedule_next_idle_glitch(&mut self, now: Instant) {
        let span = IDLE_BLINK_MAX_MS.saturating_sub(IDLE_BLINK_MIN_MS) + 1;
        let delay_ms = IDLE_BLINK_MIN_MS + (self.next_rand() % span);
        self.next_idle_glitch_at = now + Duration::from_millis(delay_ms);
    }
}

fn frame_index(elapsed: Duration, interval: Duration, count: usize) -> usize {
    if count == 0 || interval.is_zero() {
        return 0;
    }
    ((elapsed.as_millis() / interval.as_millis()) as usize) % count
}

fn time_until_next_frame(elapsed: Duration, interval: Duration) -> Duration {
    let step = interval.as_millis().max(1);
    let rem = elapsed.as_millis() % step;
    Duration::from_millis((step - rem) as u64)
}

#[cfg(test)]
#[path = "../../../tests/pet/state_tests.rs"]
mod tests;
