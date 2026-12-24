use std::collections::HashMap;

use crate::model::{BorderStyle, PinToggleOutcome, PinnedWindowInfo};

/// Platform-independent tracker for multiple pinned windows and their shared border style.
#[derive(Debug, Clone)]
pub struct PinWindowManager {
    pinned: HashMap<isize, PinnedWindowInfo>,
    style: BorderStyle,
}

impl Default for PinWindowManager {
    fn default() -> Self {
        Self::new(BorderStyle::default())
    }
}

impl PinWindowManager {
    /// Creates an empty [`PinWindowManager`] using `style`.
    pub fn new(style: BorderStyle) -> Self {
        Self {
            pinned: HashMap::new(),
            style,
        }
    }

    /// Returns the active border style configuration.
    pub fn border_style(&self) -> BorderStyle {
        self.style
    }

    /// Updates the border style applied to pinned window overlays.
    pub fn set_border_style(&mut self, style: BorderStyle) {
        self.style = style;
    }

    /// Returns `true` if `hwnd` is currently tracked as pinned.
    pub fn is_pinned(&self, hwnd: isize) -> bool {
        self.pinned.contains_key(&hwnd)
    }

    /// Returns the total number of currently pinned windows.
    pub fn count(&self) -> usize {
        self.pinned.len()
    }

    /// Returns metadata for `hwnd` if currently pinned.
    pub fn get(&self, hwnd: isize) -> Option<&PinnedWindowInfo> {
        self.pinned.get(&hwnd)
    }

    /// Returns all currently pinned raw window handles.
    pub fn pinned_hwnds(&self) -> Vec<isize> {
        self.pinned.keys().copied().collect()
    }

    /// Returns all pinned windows ordered by pin timestamp, then window handle.
    pub fn list_pinned(&self) -> Vec<PinnedWindowInfo> {
        let mut items: Vec<PinnedWindowInfo> = self.pinned.values().cloned().collect();
        items.sort_by_key(|info| (info.pinned_at_unix_ms, info.hwnd));
        items
    }

    /// Toggles `info.hwnd` in the pinned set, deduplicating by handle.
    pub fn toggle(&mut self, info: PinnedWindowInfo) -> PinToggleOutcome {
        if let Some(removed) = self.pinned.remove(&info.hwnd) {
            PinToggleOutcome::Unpinned {
                hwnd: removed.hwnd,
                title: removed.title,
            }
        } else {
            let outcome = PinToggleOutcome::Pinned(info.clone());
            self.pinned.insert(info.hwnd, info);
            outcome
        }
    }

    /// Inserts or updates a pinned window entry, returning `true` if it was newly added.
    pub fn mark_pinned(&mut self, info: PinnedWindowInfo) -> bool {
        self.pinned.insert(info.hwnd, info).is_none()
    }

    /// Removes `hwnd` from the pinned set when explicitly unpinned.
    pub fn mark_unpinned(&mut self, hwnd: isize) -> Option<PinnedWindowInfo> {
        self.pinned.remove(&hwnd)
    }

    /// Removes `hwnd` from the pinned set when the underlying window is destroyed.
    pub fn remove_destroyed(&mut self, hwnd: isize) -> Option<PinnedWindowInfo> {
        self.pinned.remove(&hwnd)
    }

    /// Clears all pinned entries and returns them for platform `HWND_NOTOPMOST` restoration.
    pub fn clear_all(&mut self) -> Vec<PinnedWindowInfo> {
        let mut items: Vec<PinnedWindowInfo> = self.pinned.drain().map(|(_, v)| v).collect();
        items.sort_by_key(|info| (info.pinned_at_unix_ms, info.hwnd));
        items
    }
}

#[cfg(test)]
#[path = "../../../tests/pin_window/manager_tests.rs"]
mod tests;
