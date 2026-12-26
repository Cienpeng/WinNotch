mod agent;
mod features;
mod general;
mod hover;
mod pet;
mod shortcuts;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::CoreStateError;

pub use agent::{
    AgentStatusConfig, DEFAULT_AGENT_DONE_DISPLAY_SECS, DEFAULT_AGENT_PORT,
    DEFAULT_AGENT_STALE_WORKING_SECS,
};
pub use features::{
    CLIPBOARD_DEFAULT_IMAGE_CACHE_MB, CLIPBOARD_DEFAULT_ITEMS, CLIPBOARD_MAX_IMAGE_CACHE_MB,
    CLIPBOARD_MAX_ITEMS, CLIPBOARD_MIN_IMAGE_CACHE_MB, CLIPBOARD_MIN_ITEMS, FeatureId,
    FeatureToggles, SidebarTab,
};
pub use general::{
    AvoidMode, GeneralConfig, IdleMode, UI_SCALE_DEFAULT_TENTHS, UI_SCALE_MAX_FACTOR,
    UI_SCALE_MAX_TENTHS, UI_SCALE_MIN_FACTOR, UI_SCALE_MIN_TENTHS, UI_SCALE_STEP, UiScale,
};
pub use hover::{HoverAction, HoverConfig};
pub use pet::{DEFAULT_PET_SKIN_ID, PetConfig};
pub use shortcuts::{
    DEFAULT_LAUNCHER_SHORTCUT, DEFAULT_PIN_SHORTCUT, DEFAULT_SIDEBAR_BLACKHOLE_SHORTCUT,
    DEFAULT_SIDEBAR_CLIPBOARD_SHORTCUT, DEFAULT_SIDEBAR_FILE_LOCK_SHORTCUT,
    DEFAULT_SIDEBAR_SHORTCUT, DEFAULT_SIDEBAR_STICKER_BOARD_SHORTCUT,
    DEFAULT_SIDEBAR_STICKY_NOTE_SHORTCUT, ParsedShortcut, ShortcutId, ShortcutsConfig,
};

/// Returns the per-user WinNotch configuration and data directory (`%LOCALAPPDATA%/WinNotch`).
pub fn default_data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("WinNotch")
}

/// Returns the default `config.toml` path inside [`default_data_dir`].
pub fn default_config_path() -> PathBuf {
    default_data_dir().join("config.toml")
}

/// Persistent user configuration shared across windows and background services.
///
/// Field ordering matters for TOML: flattened scalar fields in `general` must serialize
/// before the `[features]`, `[hover]`, and `[pet]` tables.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(flatten)]
    general: GeneralConfig,
    #[serde(default)]
    features: FeatureToggles,
    #[serde(default)]
    hover: HoverConfig,
    #[serde(default)]
    pet: PetConfig,
    #[serde(default)]
    agent: AgentStatusConfig,
    #[serde(default)]
    shortcuts: ShortcutsConfig,
}

impl AppConfig {
    /// Creates a new configuration with default settings.
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads `config.toml` from `path`; returns [`Self::default`] when the file does not exist.
    pub fn load_from_path(path: &Path) -> Result<Self, CoreStateError> {
        match std::fs::read_to_string(path) {
            Ok(content) => toml::from_str::<Self>(&content)
                .map_err(|err| CoreStateError::ConfigParse(err.to_string())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(CoreStateError::ConfigIo(err.to_string())),
        }
    }

    /// Loads configuration from [`default_config_path`].
    pub fn load_default() -> Result<Self, CoreStateError> {
        Self::load_from_path(&default_config_path())
    }

    /// Atomically writes `config.toml` via a unique temporary sibling file and rename with retry.
    pub fn save_to_path(&self, path: &Path) -> Result<(), CoreStateError> {
        static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
        static SAVE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        let _guard = SAVE_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| CoreStateError::ConfigIo(err.to_string()))?;
        }
        let serialized = toml::to_string_pretty(self)
            .map_err(|err| CoreStateError::ConfigParse(err.to_string()))?;
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!(
            ".{}.{}.{}.tmp",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("config.toml"),
            std::process::id(),
            seq
        );
        let tmp_path = path.with_file_name(tmp_name);
        let write_result = (|| -> Result<(), std::io::Error> {
            let mut file = std::fs::File::create(&tmp_path)?;
            file.write_all(serialized.as_bytes())?;
            file.flush()?;
            Ok(())
        })();
        if let Err(err) = write_result {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(CoreStateError::ConfigIo(err.to_string()));
        }
        let mut last_err = None;
        for attempt in 0..3 {
            match std::fs::rename(&tmp_path, path) {
                Ok(()) => return Ok(()),
                Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied && attempt < 2 => {
                    last_err = Some(err);
                    std::thread::sleep(Duration::from_millis(15 * (attempt as u64 + 1)));
                }
                Err(err) => {
                    last_err = Some(err);
                    break;
                }
            }
        }
        let _ = std::fs::remove_file(&tmp_path);
        Err(CoreStateError::ConfigIo(
            last_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "failed to rename config file".to_owned()),
        ))
    }

    /// Atomically saves configuration to [`default_config_path`].
    pub fn save_default(&self) -> Result<(), CoreStateError> {
        self.save_to_path(&default_config_path())
    }

    /// Resets all fields back to default values.
    pub fn reset_defaults(&mut self) {
        *self = Self::default();
    }

    /// Returns the configured top-edge conflict-avoidance mode.
    pub fn avoid_mode(&self) -> AvoidMode {
        self.general.avoid_mode()
    }

    /// Returns the configured idle display mode.
    pub fn idle_mode(&self) -> IdleMode {
        self.general.idle_mode()
    }

    /// Returns a copy with the conflict-avoidance mode replaced.
    pub fn with_avoid_mode(mut self, mode: AvoidMode) -> Self {
        self.general.set_avoid_mode(mode);
        self
    }

    /// Returns a copy with the idle display mode replaced.
    pub fn with_idle_mode(mut self, mode: IdleMode) -> Self {
        self.general.set_idle_mode(mode);
        self
    }

    /// Updates the conflict-avoidance mode in place.
    pub fn set_avoid_mode(&mut self, mode: AvoidMode) {
        self.general.set_avoid_mode(mode);
    }

    /// Updates the idle display mode in place.
    pub fn set_idle_mode(&mut self, mode: IdleMode) {
        self.general.set_idle_mode(mode);
    }

    /// Returns the active discrete UI scale preset.
    pub fn ui_scale(&self) -> UiScale {
        self.general.ui_scale()
    }

    /// Returns the active numeric UI scale factor.
    pub fn ui_scale_factor(&self) -> f32 {
        self.general.ui_scale().factor()
    }

    /// Returns a copy with the UI scale preset replaced.
    pub fn with_ui_scale(mut self, scale: UiScale) -> Self {
        self.general.set_ui_scale(scale);
        self
    }

    /// Updates the UI scale in place.
    pub fn set_ui_scale(&mut self, scale: UiScale) {
        self.general.set_ui_scale(scale);
    }

    /// Returns whether dark mode is enabled for the sidebar and settings windows.
    pub fn dark_mode(&self) -> bool {
        self.general.dark_mode()
    }

    /// Returns a copy with `dark_mode` replaced.
    pub fn with_dark_mode(mut self, enabled: bool) -> Self {
        self.general.set_dark_mode(enabled);
        self
    }

    /// Updates whether dark mode is enabled.
    pub fn set_dark_mode(&mut self, enabled: bool) {
        self.general.set_dark_mode(enabled);
    }

    /// Returns whether non-music browser SMTC sessions should be ignored.
    pub fn ignore_browser_sessions(&self) -> bool {
        self.general.ignore_browser_sessions()
    }

    /// Returns a copy with `ignore_browser_sessions` replaced.
    pub fn with_ignore_browser_sessions(mut self, ignore: bool) -> Self {
        self.general.set_ignore_browser_sessions(ignore);
        self
    }

    /// Updates whether non-music browser SMTC sessions should be ignored.
    pub fn set_ignore_browser_sessions(&mut self, ignore: bool) {
        self.general.set_ignore_browser_sessions(ignore);
    }

    /// Returns whether launch-at-login is enabled.
    pub fn auto_start(&self) -> bool {
        self.general.auto_start()
    }

    /// Returns a copy with `auto_start` replaced.
    pub fn with_auto_start(mut self, enabled: bool) -> Self {
        self.general.set_auto_start(enabled);
        self
    }

    /// Updates whether launch-at-login is enabled.
    pub fn set_auto_start(&mut self, enabled: bool) {
        self.general.set_auto_start(enabled);
    }

    /// Returns read-only feature module toggles.
    pub fn features(&self) -> &FeatureToggles {
        &self.features
    }

    /// Returns mutable feature module toggles.
    pub fn features_mut(&mut self) -> &mut FeatureToggles {
        &mut self.features
    }

    /// Replaces the entire [`FeatureToggles`] section.
    pub fn set_features(&mut self, features: FeatureToggles) {
        self.features = features;
    }

    /// Returns a copy with [`FeatureToggles`] replaced.
    pub fn with_features(mut self, features: FeatureToggles) -> Self {
        self.features = features;
        self
    }

    /// Returns read-only hover bar configuration.
    pub fn hover(&self) -> &HoverConfig {
        &self.hover
    }

    /// Returns mutable hover bar configuration.
    pub fn hover_mut(&mut self) -> &mut HoverConfig {
        &mut self.hover
    }

    /// Replaces the entire [`HoverConfig`] section.
    pub fn set_hover(&mut self, hover: HoverConfig) {
        self.hover = hover;
    }

    /// Returns a copy with [`HoverConfig`] replaced.
    pub fn with_hover(mut self, hover: HoverConfig) -> Self {
        self.hover = hover;
        self
    }

    /// Returns read-only desktop pet configuration.
    pub fn pet(&self) -> &PetConfig {
        &self.pet
    }

    /// Returns mutable desktop pet configuration.
    pub fn pet_mut(&mut self) -> &mut PetConfig {
        &mut self.pet
    }

    /// Replaces the entire [`PetConfig`] section.
    pub fn set_pet(&mut self, pet: PetConfig) {
        self.pet = pet;
    }

    /// Returns a copy with [`PetConfig`] replaced.
    pub fn with_pet(mut self, pet: PetConfig) -> Self {
        self.pet = pet;
        self
    }

    /// Returns read-only Agent status monitoring configuration.
    pub fn agent(&self) -> &AgentStatusConfig {
        &self.agent
    }

    /// Returns mutable Agent status monitoring configuration.
    pub fn agent_mut(&mut self) -> &mut AgentStatusConfig {
        &mut self.agent
    }

    /// Replaces the entire [`AgentStatusConfig`] section.
    pub fn set_agent(&mut self, agent: AgentStatusConfig) {
        self.agent = agent;
    }

    /// Returns a copy with [`AgentStatusConfig`] replaced.
    pub fn with_agent(mut self, agent: AgentStatusConfig) -> Self {
        self.agent = agent;
        self
    }

    /// Returns read-only global shortcuts configuration.
    pub fn shortcuts(&self) -> &ShortcutsConfig {
        &self.shortcuts
    }

    /// Returns mutable global shortcuts configuration.
    pub fn shortcuts_mut(&mut self) -> &mut ShortcutsConfig {
        &mut self.shortcuts
    }

    /// Replaces the entire [`ShortcutsConfig`] section.
    pub fn set_shortcuts(&mut self, shortcuts: ShortcutsConfig) {
        self.shortcuts = shortcuts;
    }

    /// Returns a copy with [`ShortcutsConfig`] replaced.
    pub fn with_shortcuts(mut self, shortcuts: ShortcutsConfig) -> Self {
        self.shortcuts = shortcuts;
        self
    }

    /// Returns `true` when background system telemetry sampling should be active.
    pub fn needs_telemetry(&self) -> bool {
        self.features.pet() || self.general.idle_mode() == IdleMode::SystemBar
    }

    /// Returns active standby hover actions filtered against enabled feature modules.
    pub fn effective_hover_actions(&self) -> Vec<HoverAction> {
        self.hover.effective_actions(&self.features)
    }
}

#[cfg(test)]
#[path = "../../../../tests/core_state/config/mod_tests.rs"]
mod tests;
