use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use core_state::FeatureToggles;
use gpui_kit::assets::IconName;
use gpui_kit::{AsyncApp, Context, SharedString, Task};

use crate::theme::{DROP_HUB_HEIGHT_NO_PET, DROP_HUB_HEIGHT_WITH_PET};

use super::NotchView;

/// Watchdog interval verifying an active drag has not left the notch without a `DragLeave` event.
pub(super) const DROP_HUB_WATCHDOG_TIMEOUT: Duration = Duration::from_millis(300);

/// Display duration for the brief post-drop confirmation capsule inside the notch.
pub(super) const DROP_HUB_TOAST_DURATION: Duration = Duration::from_millis(1200);

/// Drop destination slots exposed by the expanded top notch drop hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum DropTarget {
    Blackhole,
    FileLock,
    StickerBoard,
}

impl DropTarget {
    /// Concise 2-character Chinese label rendered inside the slot capsule.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Blackhole => "黑洞",
            Self::FileLock => "死锁",
            Self::StickerBoard => "贴图",
        }
    }

    /// Stable GPUI element ID for this drop slot.
    pub(crate) const fn element_id(self) -> &'static str {
        match self {
            Self::Blackhole => "drop-hub-blackhole",
            Self::FileLock => "drop-hub-file-lock",
            Self::StickerBoard => "drop-hub-sticker-board",
        }
    }

    /// Semantic Lucide icon paired with the slot label.
    pub(crate) const fn icon(self) -> IconName {
        match self {
            Self::Blackhole => IconName::Inbox,
            Self::FileLock => IconName::FileLock,
            Self::StickerBoard => IconName::Images,
        }
    }
}

/// Returns `true` when at least one drop-hub target module is enabled in Settings.
pub(crate) const fn has_any_drop_hub_feature(toggles: &FeatureToggles) -> bool {
    toggles.blackhole() || toggles.file_lock() || toggles.sticker_board()
}

/// Computes the ordered drop slots visible for the current feature toggles and dragged paths.
///
/// - Strictly respects each module's true switch in [`FeatureToggles`].
/// - Shows [`DropTarget::StickerBoard`] when `sticker_board` is enabled and either `dragged_paths`
///   is not yet known (empty during early wake) or contains at least one supported image path.
pub(crate) fn visible_drop_targets(
    toggles: &FeatureToggles,
    dragged_paths: &[PathBuf],
) -> Vec<DropTarget> {
    let mut targets = Vec::with_capacity(3);
    if toggles.blackhole() {
        targets.push(DropTarget::Blackhole);
    }
    if toggles.file_lock() {
        targets.push(DropTarget::FileLock);
    }
    if toggles.sticker_board()
        && (dragged_paths.is_empty()
            || dragged_paths
                .iter()
                .any(|p| sticker_board::is_supported_image_path(p)))
    {
        targets.push(DropTarget::StickerBoard);
    }
    targets
}

/// Filters `paths` down to supported raster image paths (`png`/`jpg`/`jpeg`/`webp`/`bmp`).
pub(crate) fn filter_supported_image_paths(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|path| sticker_board::is_supported_image_path(path))
        .cloned()
        .collect()
}

/// Formats file paths for clipboard copy: single path directly, multiple paths newline-joined.
#[allow(dead_code)]
pub(crate) fn format_paths_for_clipboard(paths: &[PathBuf]) -> String {
    match paths {
        [] => String::new(),
        [single] => single.to_string_lossy().into_owned(),
        many => many
            .iter()
            .map(|p| p.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// Computes baseline logical `(body_width, height)` for the expanded drop hub at `1.0x` scale.
pub(crate) const fn drop_hub_body_size(slot_count: usize, pet_enabled: bool) -> (f32, f32) {
    let width = match slot_count {
        0 | 1 => 210.0,
        2 => 286.0,
        _ => 360.0,
    };
    let height = if pet_enabled {
        DROP_HUB_HEIGHT_WITH_PET
    } else {
        DROP_HUB_HEIGHT_NO_PET
    };
    (width, height)
}

/// Normalizes a local path for case-insensitive Windows comparison without touching the filesystem.
pub(super) fn normalized_path_key(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let raw = resolved.to_string_lossy();
    let cleaned = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        raw.into_owned()
    };
    #[cfg(target_os = "windows")]
    {
        cleaned.to_ascii_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        cleaned
    }
}

/// Short-lived confirmation or warning capsule displayed inside the notch after a drop.
#[derive(Debug, Clone)]
pub(super) struct DropToast {
    pub(super) icon: IconName,
    pub(super) message: SharedString,
    pub(super) is_warning: bool,
}

/// Local `NotchView` state driving external file drag tracking, watchdog auto-collapse, and toasts.
#[derive(Default)]
pub(super) struct DropHubNotchState {
    drag_active: bool,
    dragged_paths: Vec<PathBuf>,
    hovered_target: Option<DropTarget>,
    last_drag_move: Option<Instant>,
    toast: Option<DropToast>,
    _watchdog_task: Option<Task<()>>,
    _toast_task: Option<Task<()>>,
}

impl DropHubNotchState {
    pub(super) fn drag_active(&self) -> bool {
        self.drag_active
    }

    pub(super) fn dragged_paths(&self) -> &[PathBuf] {
        &self.dragged_paths
    }

    pub(super) fn hovered_target(&self) -> Option<DropTarget> {
        self.hovered_target
    }

    pub(super) fn toast(&self) -> Option<&DropToast> {
        self.toast.as_ref()
    }

    pub(super) fn last_drag_move(&self) -> Option<Instant> {
        self.last_drag_move
    }

    /// Records an external drag movement over the notch and arms the anti-stuck watchdog.
    ///
    /// Returns `(became_active, visual_changed)`.
    pub(super) fn record_drag_move(
        &mut self,
        paths: &[PathBuf],
        cx: &mut Context<NotchView>,
    ) -> (bool, bool) {
        let became_active = !self.drag_active;
        let mut visual_changed = became_active;
        self.drag_active = true;
        self.last_drag_move = Some(Instant::now());
        if self.dragged_paths.as_slice() != paths {
            self.dragged_paths = paths.to_vec();
            visual_changed = true;
        }
        if self._watchdog_task.is_none() {
            self.arm_watchdog(DROP_HUB_WATCHDOG_TIMEOUT, cx);
        }
        (became_active, visual_changed)
    }

    /// Updates which slot is currently hovered during drag movement; returns `true` if changed.
    pub(super) fn update_slot_hover(&mut self, target: DropTarget, inside: bool) -> bool {
        if inside {
            if self.hovered_target != Some(target) {
                self.hovered_target = Some(target);
                return true;
            }
        } else if self.hovered_target == Some(target) {
            self.hovered_target = None;
            return true;
        }
        false
    }

    /// Schedules the next anti-stuck watchdog check after `delay`.
    pub(super) fn arm_watchdog(&mut self, delay: Duration, cx: &mut Context<NotchView>) {
        self._watchdog_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |view, cx| {
                view.handle_drop_hub_watchdog_tick(cx);
            });
        }));
    }

    /// Clears the stored watchdog handle before evaluating the timeout tick.
    pub(super) fn clear_watchdog_handle(&mut self) {
        self._watchdog_task = None;
    }

    /// Exits active drop-hub drag tracking and clears transient hover/path state.
    pub(super) fn clear_drag(&mut self) -> bool {
        let had_state =
            self.drag_active || self.hovered_target.is_some() || !self.dragged_paths.is_empty();
        self.drag_active = false;
        self.hovered_target = None;
        self.dragged_paths.clear();
        self.last_drag_move = None;
        self._watchdog_task = None;
        had_state
    }

    /// Displays a brief `1.2s` confirmation or warning toast capsule inside the notch.
    pub(super) fn show_toast(
        &mut self,
        icon: IconName,
        message: impl Into<SharedString>,
        is_warning: bool,
        cx: &mut Context<NotchView>,
    ) {
        self.toast = Some(DropToast {
            icon,
            message: message.into(),
            is_warning,
        });
        self._toast_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            cx.background_executor()
                .timer(DROP_HUB_TOAST_DURATION)
                .await;
            let _ = this.update(cx, |view, cx| {
                view.clear_drop_hub_toast();
                cx.notify();
            });
        }));
    }

    pub(super) fn clear_toast(&mut self) {
        self.toast = None;
        self._toast_task = None;
    }
}

#[cfg(test)]
#[path = "../../../../../tests/app/ui/notch/drop_hub_tests.rs"]
mod tests;
