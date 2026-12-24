use serde::{Deserialize, Serialize};

/// Identifier of the default bundled pet skin.
pub const DEFAULT_PET_SKIN_ID: &str = "hakimi";

fn default_true() -> bool {
    true
}

fn default_skin_id() -> String {
    DEFAULT_PET_SKIN_ID.to_owned()
}

/// Desktop pet preferences persisted under `[pet]` in `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetConfig {
    #[serde(default = "default_skin_id")]
    skin_id: String,
    #[serde(default = "default_true")]
    show_in_music: bool,
}

impl Default for PetConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl PetConfig {
    /// Creates a [`PetConfig`] with the default skin (`"hakimi"`) and music-slot replacement enabled.
    pub fn new() -> Self {
        Self {
            skin_id: default_skin_id(),
            show_in_music: true,
        }
    }

    /// Returns the configured skin identifier.
    pub fn skin_id(&self) -> &str {
        &self.skin_id
    }

    /// Updates the configured skin identifier, returning `true` when it changed.
    pub fn set_skin_id(&mut self, skin_id: impl Into<String>) -> bool {
        let next = skin_id.into();
        let trimmed = next.trim();
        let resolved = if trimmed.is_empty() {
            DEFAULT_PET_SKIN_ID
        } else {
            trimmed
        };
        if self.skin_id == resolved {
            return false;
        }
        self.skin_id.clear();
        self.skin_id.push_str(resolved);
        true
    }

    /// Returns a copy with the skin identifier replaced.
    pub fn with_skin_id(mut self, skin_id: impl Into<String>) -> Self {
        self.set_skin_id(skin_id);
        self
    }

    /// Returns whether the pet replaces the left audio spectrum while music is playing.
    pub const fn show_in_music(&self) -> bool {
        self.show_in_music
    }

    /// Updates whether the pet replaces the left audio spectrum during playback.
    /// Returns `true` when the value changed.
    pub fn set_show_in_music(&mut self, show: bool) -> bool {
        if self.show_in_music == show {
            return false;
        }
        self.show_in_music = show;
        true
    }

    /// Returns a copy with `show_in_music` replaced.
    pub fn with_show_in_music(mut self, show: bool) -> Self {
        self.show_in_music = show;
        self
    }
}
