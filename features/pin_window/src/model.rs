/// Visual styling for the lightweight hollow highlight border rendered around pinned windows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderStyle {
    /// RGB border tint color (default `#38BDF8` sky blue).
    pub color_rgb: [u8; 3],
    /// Opacity in `0.0..=1.0`.
    pub opacity: f32,
    /// Logical border stroke thickness in pixels (default `1.5px`).
    pub thickness_px: f32,
    /// Logical corner radius for non-maximized Windows 11 windows (default `8.0px`).
    pub corner_radius_px: f32,
}

impl Default for BorderStyle {
    fn default() -> Self {
        Self {
            color_rgb: [0x38, 0xBD, 0xF8],
            opacity: 0.92,
            thickness_px: 1.5,
            corner_radius_px: 8.0,
        }
    }
}

impl BorderStyle {
    /// Returns opacity clamped to `[0.0, 1.0]`.
    pub fn clamped_opacity(&self) -> f32 {
        if self.opacity.is_finite() {
            self.opacity.clamp(0.0, 1.0)
        } else {
            0.92
        }
    }

    /// Returns stroke thickness clamped to `[1.0, 12.0]` logical pixels.
    pub fn clamped_thickness(&self) -> f32 {
        if self.thickness_px.is_finite() {
            self.thickness_px.clamp(1.0, 12.0)
        } else {
            1.5
        }
    }
}

/// Metadata recorded for each currently pinned top-level window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedWindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub class_name: String,
    pub process_id: u32,
    pub pinned_at_unix_ms: u64,
}

impl PinnedWindowInfo {
    /// Constructs a [`PinnedWindowInfo`] snapshot.
    pub fn new(
        hwnd: isize,
        title: String,
        class_name: String,
        process_id: u32,
        pinned_at_unix_ms: u64,
    ) -> Self {
        Self {
            hwnd,
            title,
            class_name,
            process_id,
            pinned_at_unix_ms,
        }
    }
}

/// Result of toggling a window's Always-on-Top state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinToggleOutcome {
    Pinned(PinnedWindowInfo),
    Unpinned { hwnd: isize, title: String },
}
