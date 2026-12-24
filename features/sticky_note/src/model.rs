use serde::{Deserialize, Serialize};

/// Single persisted sticky-note todo item displayed in the sidebar and optionally pinned to the notch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickyNote {
    id: String,
    text: String,
    pinned: bool,
    created_at: u64,
}

impl StickyNote {
    /// Creates a new unpinned [`StickyNote`] with the given identifier, normalized text, and timestamp.
    pub fn new(id: String, text: String, created_at: u64) -> Self {
        Self {
            id,
            text,
            pinned: false,
            created_at,
        }
    }

    /// Returns the unique note identifier.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Returns the trimmed note text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns whether this note is currently pinned to the top notch.
    pub const fn pinned(&self) -> bool {
        self.pinned
    }

    /// Returns the creation timestamp in Unix seconds.
    pub const fn created_at(&self) -> u64 {
        self.created_at
    }

    pub(crate) fn set_pinned(&mut self, pinned: bool) {
        self.pinned = pinned;
    }
}
