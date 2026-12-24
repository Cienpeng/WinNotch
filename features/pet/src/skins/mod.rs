mod hakimi;

/// Semantic animation poses supported by every registered [`PetSkin`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PetPose {
    #[default]
    Idle,
    Happy,
    Drag,
    Music,
    Overload,
    Sleep,
}

/// Metadata and frame accessor for a modular pixel pet skin.
///
/// To add a new skin matching `hakimi.rs` (`palette_color` + 6 `FRAMES_*` 20×20 arrays),
/// place the file under `features/pet/src/skins/`, add `mod new_skin;`, and append
/// `register_skin!("new_id", "显示名", new_skin)` to [`ALL_SKINS`].
#[derive(Clone, Copy)]
pub struct PetSkin {
    id: &'static str,
    name: &'static str,
    width: u16,
    height: u16,
    palette: fn(u8) -> Option<u32>,
    frame_count_fn: fn(PetPose) -> usize,
    row_at_fn: fn(PetPose, usize, usize) -> Option<&'static str>,
}

impl PetSkin {
    /// Returns the stable machine identifier persisted in `config.toml`.
    pub const fn id(&self) -> &'static str {
        self.id
    }

    /// Returns the concise Chinese display name shown in settings.
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// Returns the sprite grid width in pixels.
    pub const fn width(&self) -> u16 {
        self.width
    }

    /// Returns the sprite grid height in pixels.
    pub const fn height(&self) -> u16 {
        self.height
    }

    /// Returns the number of frames available for `pose`.
    pub fn frame_count(&self, pose: PetPose) -> usize {
        (self.frame_count_fn)(pose)
    }

    /// Returns the ASCII row string for `pose`, `frame_idx`, and row `y`.
    pub fn row_at(&self, pose: PetPose, frame_idx: usize, y: u16) -> Option<&'static str> {
        (self.row_at_fn)(pose, frame_idx, y as usize)
    }

    /// Resolves the `0xRRGGBB` color for a palette byte, or `None` for transparent pixels.
    pub fn color_for_byte(&self, ch: u8) -> Option<u32> {
        (self.palette)(ch)
    }

    /// Resolves the `0xRRGGBB` color of the pixel at `(x, y)` in `pose` / `frame_idx`.
    pub fn pixel_color(&self, pose: PetPose, frame_idx: usize, x: u16, y: u16) -> Option<u32> {
        let row = self.row_at(pose, frame_idx, y)?;
        let ch = *row.as_bytes().get(x as usize)?;
        self.color_for_byte(ch)
    }
}

/// Declares a [`PetSkin`] entry for any module matching `hakimi.rs`'s layout:
/// `palette_color(u8) -> Option<u32>` and 6 `FRAMES_*` (`&[&[&str; 20]]`) constants.
macro_rules! register_skin {
    ($id:literal, $name:literal, $skin_mod:ident) => {{
        fn frames(pose: PetPose) -> &'static [&'static [&'static str; 20]] {
            match pose {
                PetPose::Idle => $skin_mod::FRAMES_IDLE,
                PetPose::Happy => $skin_mod::FRAMES_HAPPY,
                PetPose::Drag => $skin_mod::FRAMES_DRAG,
                PetPose::Music => $skin_mod::FRAMES_MUSIC,
                PetPose::Overload => $skin_mod::FRAMES_OVERLOAD,
                PetPose::Sleep => $skin_mod::FRAMES_SLEEP,
            }
        }
        fn frame_count(pose: PetPose) -> usize {
            frames(pose).len()
        }
        fn row_at(pose: PetPose, frame_idx: usize, row_idx: usize) -> Option<&'static str> {
            let list = frames(pose);
            let frame = list.get(frame_idx % list.len().max(1))?;
            frame.get(row_idx).copied()
        }
        PetSkin {
            id: $id,
            name: $name,
            width: 20,
            height: 20,
            palette: $skin_mod::palette_color,
            frame_count_fn: frame_count,
            row_at_fn: row_at,
        }
    }};
}

const ALL_SKINS: &[PetSkin] = &[register_skin!("hakimi", "哈基米", hakimi)];
// const ALL_SKINS: &[PetSkin] = &[
//     register_skin!("hakimi", "哈基米", hakimi),
//     register_skin!("new_pet", "新宠物名", new_pet),
// ];

/// Returns all registered pixel pet skins in display order.
pub const fn all_skins() -> &'static [PetSkin] {
    ALL_SKINS
}

/// Returns the default bundled pet skin (`"hakimi"`).
pub const fn default_skin() -> &'static PetSkin {
    &ALL_SKINS[0]
}

/// Looks up a skin by `id`, falling back safely to [`default_skin`] when not found.
pub fn get_skin(id: &str) -> &'static PetSkin {
    ALL_SKINS
        .iter()
        .find(|skin| skin.id == id)
        .unwrap_or_else(default_skin)
}

#[cfg(test)]
#[path = "../../../../tests/pet/skins/mod_tests.rs"]
mod tests;
