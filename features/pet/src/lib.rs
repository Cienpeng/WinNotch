pub mod skins;
pub mod state;

pub use skins::{PetPose, PetSkin, all_skins, default_skin, get_skin};
pub use state::{
    AGENT_WORKING_FRAME_INTERVAL, CPU_OVERLOAD_THRESHOLD, GPU_OVERLOAD_THRESHOLD,
    IDLE_BLINK_DURATION, IDLE_BLINK_MAX_MS, IDLE_BLINK_MIN_MS, INTERACTION_DURATION,
    MEM_OVERLOAD_THRESHOLD, MUSIC_FRAME_INTERVAL, PetAgentMood, PetStateMachine, PetTick,
    PetViewState, SLEEP_IDLE_SECS,
};
