use gpui_kit::{FontWeight, Hsla, Pixels, black, px, rgba, white};

/// Fixed maximum logical width of `notch_win` sized to fit `MediaExpanded` S-shoulders at `1.5x`.
pub(crate) const NOTCH_CANVAS_WIDTH: f32 = 1120.0;

/// Fixed maximum logical height of `notch_win` sized to fit `MediaExpanded` and spring overshoot at `1.5x`.
pub(crate) const NOTCH_CANVAS_HEIGHT: f32 = 252.0;

/// Fixed logical width of `sidebar_win` (AGENT.md 4.1).
pub(crate) const SIDEBAR_WIDTH: f32 = 360.0;

/// Width of the left vertical icon rail inside `sidebar_win`.
pub(crate) const SIDEBAR_RAIL_WIDTH: f32 = 48.0;

/// Logical width and height of the independent centered `settings_win`.
pub(crate) const SETTINGS_WIDTH: f32 = 740.0;
pub(crate) const SETTINGS_HEIGHT: f32 = 560.0;

/// Fraction of primary work-area height occupied by `sidebar_win` (AGENT.md 4.1).
pub(crate) const SIDEBAR_HEIGHT_RATIO: f32 = 0.85;

/// Inner visible width of the floating launcher capsule and results card.
pub(crate) const LAUNCHER_CARD_WIDTH: f32 = 680.0;

/// Primary GPUI `BoxShadow` Gaussian sigma (`blur_radius`) and vertical offset for launcher cards.
///
/// GPUI's D3D11 shader treats `blur_radius` directly as Gaussian `sigma` (not CSS `2 * sigma`),
/// so outer transparent margins must stay >= `3.0 * sigma` after accounting for `offset.y`.
pub(crate) const LAUNCHER_SHADOW_BLUR: f32 = 8.0;
pub(crate) const LAUNCHER_SHADOW_OFFSET_Y: f32 = 4.0;

/// Transparent outer margins around launcher cards so box shadows decay to zero before the HWND edge.
pub(crate) const LAUNCHER_SHADOW_PAD_X: f32 = 28.0;
pub(crate) const LAUNCHER_SHADOW_PAD_TOP: f32 = 24.0;
pub(crate) const LAUNCHER_SHADOW_PAD_BOTTOM: f32 = 32.0;

/// Height of the full-pill capsule search bar.
pub(crate) const LAUNCHER_CAPSULE_HEIGHT: f32 = 56.0;

/// Transparent vertical gap separating the capsule search bar from the results card.
pub(crate) const LAUNCHER_CARD_GAP: f32 = 10.0;

/// Height of the detached results card when expanded.
pub(crate) const LAUNCHER_RESULTS_CARD_HEIGHT: f32 = 410.0;

/// Total logical width of the transparent `launcher_win` canvas (cards + horizontal shadow pads).
pub(crate) const LAUNCHER_WIDTH: f32 = LAUNCHER_CARD_WIDTH + LAUNCHER_SHADOW_PAD_X * 2.0;

/// Base logical height of the compact empty-input `launcher_win` (capsule + shadow margins).
pub(crate) const LAUNCHER_COMPACT_HEIGHT: f32 =
    LAUNCHER_SHADOW_PAD_TOP + LAUNCHER_CAPSULE_HEIGHT + LAUNCHER_SHADOW_PAD_BOTTOM;

/// Base logical height of the expanded `launcher_win` (capsule + gap + results card + shadow margins).
pub(crate) const LAUNCHER_HEIGHT: f32 = LAUNCHER_SHADOW_PAD_TOP
    + LAUNCHER_CAPSULE_HEIGHT
    + LAUNCHER_CARD_GAP
    + LAUNCHER_RESULTS_CARD_HEIGHT
    + LAUNCHER_SHADOW_PAD_BOTTOM;

/// Top offset ratio of the work area for `launcher_win` (golden visual height ~20%).
pub(crate) const LAUNCHER_TOP_RATIO: f32 = 0.20;

/// Logical `(body_width, height)` for `IdleMode::MinimalNotch` at `1.0x`.
pub(crate) const IDLE_MINIMAL_SIZE: (f32, f32) = (230.0, 36.0);

/// Thin top-edge hotzone logical `(width, height)` when `IdleMode::AutoHide` is collapsed at `1.0x`.
pub(crate) const IDLE_AUTOHIDE_TRIGGER_SIZE: (f32, f32) = (160.0, 6.0);

/// Logical `(body_width, height)` for `IdleMode::SystemBar` at `1.0x`.
pub(crate) const IDLE_SYSBAR_SIZE: (f32, f32) = (300.0, 44.0);

/// Logical sprite size for the desktop pet inside the top notch at `1.0x`.
pub(crate) const PET_NOTCH_SIZE: f32 = 24.0;

/// Logical sprite size for each skin preview card inside the Settings Center.
pub(crate) const PET_SETTINGS_PREVIEW_SIZE: f32 = 38.0;

/// Logical `(body_width, height)` when `Idle` expands into the quick efficiency bar at `1.0x`.
pub(crate) const IDLE_EXPANDED_HEIGHT: f32 = 56.0;

/// Computes the compact horizontal body width for the standby hover bar based on visible chip count.
pub(crate) fn idle_expanded_width(action_count: usize) -> f32 {
    match action_count {
        0 => IDLE_MINIMAL_SIZE.0,
        1 => 176.0,
        2 => 264.0,
        _ => 348.0,
    }
}

/// Logical `(body_width, height)` envelope when the top notch drop hub expands at `1.0x`.
pub(crate) const BLACKHOLE_DROP_SIZE: (f32, f32) = (360.0, 110.0);

/// Logical height of the expanded top notch drop hub with/without the pet row at `1.0x`.
pub(crate) const DROP_HUB_HEIGHT_WITH_PET: f32 = 108.0;
pub(crate) const DROP_HUB_HEIGHT_NO_PET: f32 = 82.0;

/// Logical `(body_width, height)` for the brief ingest-feedback capsule at `1.0x`.
pub(crate) const BLACKHOLE_FEEDBACK_SIZE: (f32, f32) = (252.0, 42.0);

/// Logical `(body_width, height)` for the brief window-pin feedback capsule at `1.0x`.
pub(crate) const PIN_FEEDBACK_SIZE: (f32, f32) = (300.0, 42.0);

/// Logical `(body_width, height)` for the stable-width standby agent status bar at `1.0x`.
pub(crate) const AGENT_STATUS_SIZE: (f32, f32) = (276.0, 38.0);

/// Logical `(body_width, height)` for the sticky-note strip inside the top notch at `1.0x`.
pub(crate) const STICKY_NOTE_SIZE: (f32, f32) = (296.0, 38.0);

/// Calibrated notch geometry parameters at baseline height `56.0` (`1.0x` scale).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct NotchShapeParams {
    pub(crate) base_height: f32,
    pub(crate) lyrics_body_w: f32,
    pub(crate) slope_offset: f32,
    pub(crate) r_top_x: f32,
    pub(crate) r_top_y: f32,
    pub(crate) k_top_1: f32,
    pub(crate) k_top_2: f32,
    pub(crate) r_bot_x: f32,
    pub(crate) r_bot_y: f32,
    pub(crate) k_bot_1: f32,
    pub(crate) k_bot_2: f32,
}

/// Calibrated baseline notch geometry parameters (`top_total_w = 462.0` when `body_w = 350.0`).
pub(crate) const NOTCH_SHAPE_PARAMS: NotchShapeParams = NotchShapeParams {
    base_height: 56.0,
    lyrics_body_w: 350.0,
    slope_offset: 6.0,
    r_top_x: 23.0,
    r_top_y: 15.0,
    k_top_1: 0.50,
    k_top_2: 0.50,
    r_bot_x: 27.0,
    r_bot_y: 22.5,
    k_bot_1: 0.75,
    k_bot_2: 0.29,
};

/// Fixed logical body width for `MediaPlaying` and `MediaPaused` at `1.0x`.
pub(crate) const MEDIA_FIXED_WIDTH: f32 = NOTCH_SHAPE_PARAMS.lyrics_body_w;

/// Logical height for `MediaPlaying` and `MediaPaused` at `1.0x`.
pub(crate) const MEDIA_HEIGHT: f32 = NOTCH_SHAPE_PARAMS.base_height;

/// Logical `(body_width, height)` for `MediaExpanded` at `1.0x`.
pub(crate) const MEDIA_EXPANDED_SIZE: (f32, f32) = (460.0, 140.0);

/// Logical `(body_width, height)` target while retracted/hidden into the top edge at `1.0x`.
pub(crate) const HIDDEN_SIZE: (f32, f32) = (180.0, 0.0);

/// Symmetric visual slot width for left spectrum and right album cover in `MediaPlaying` at `1.0x`.
pub(crate) const MEDIA_SIDE_SLOT_WIDTH: f32 = 34.0;

/// Logical album cover size inside `MediaPlaying` / `MediaPaused` at `1.0x`.
pub(crate) const MEDIA_COVER_SIZE: f32 = 34.0;

/// Horizontal outer padding inside the compact media row at `1.0x`.
pub(crate) const MEDIA_BODY_PAD_X: f32 = 10.0;

/// Horizontal gap between spectrum, lyric column, and cover at `1.0x`.
pub(crate) const MEDIA_COL_GAP: f32 = 12.0;

/// Primary lyric font size, line height, and weight at `1.0x`.
pub(crate) const MEDIA_ORIG_FONT_SIZE: f32 = 14.5;
pub(crate) const MEDIA_ORIG_LINE_HEIGHT: f32 = 19.0;
pub(crate) const MEDIA_ORIG_FONT_WEIGHT: FontWeight = FontWeight::SEMIBOLD;

/// Secondary translation lyric font size, line height, and weight at `1.0x`.
pub(crate) const MEDIA_TRANS_FONT_SIZE: f32 = 11.5;
pub(crate) const MEDIA_TRANS_LINE_HEIGHT: f32 = 15.0;
pub(crate) const MEDIA_TRANS_FONT_WEIGHT: FontWeight = FontWeight::NORMAL;

/// Spring stiffness driving size and corner morphing.
pub(crate) const SPRING_STIFFNESS: f32 = 340.0;

/// Spring damping coefficient for smooth settle without oscillation.
pub(crate) const SPRING_DAMPING: f32 = 30.0;

/// Position threshold (logical px) below which the spring snaps to target.
pub(crate) const SPRING_SETTLE_POS_EPS: f32 = 0.25;

/// Velocity threshold (logical px/s) below which the spring stops animating.
pub(crate) const SPRING_SETTLE_VEL_EPS: f32 = 0.5;

/// Clamped maximum simulation delta step (seconds) to stay stable across frame stalls.
pub(crate) const SPRING_MAX_DT: f32 = 1.0 / 30.0;

/// Interval (seconds) for Step 1.3 mock lyric rotation during `MediaPlaying` (debug builds only).
#[cfg(debug_assertions)]
pub(crate) const MOCK_LYRIC_INTERVAL_SECS: u64 = 3;

/// Scales a baseline logical dimension by `ui_scale`.
pub(crate) fn scaled(value: f32, ui_scale: f32) -> f32 {
    value * ui_scale
}

/// Scales a baseline `(width, height)` pair by `ui_scale`.
pub(crate) fn scaled_size(base: (f32, f32), ui_scale: f32) -> (f32, f32) {
    (base.0 * ui_scale, base.1 * ui_scale)
}

/// Computes the height-adaptive corner scale factor `ui_scale * (height / (56.0 * ui_scale)).min(1.0)`.
pub(crate) fn notch_corner_scale(height: f32, ui_scale: f32) -> f32 {
    let base_h = (NOTCH_SHAPE_PARAMS.base_height * ui_scale).max(0.001);
    ui_scale * (height / base_h).clamp(0.0, 1.0)
}

/// Computes the interactive hit width `body_width + 2.0 * (rbx + slope)` excluding transparent top-flare overhang.
pub(crate) fn notch_hit_width(body_width: f32, height: f32, ui_scale: f32) -> f32 {
    let p = NOTCH_SHAPE_PARAMS;
    let cs = notch_corner_scale(height, ui_scale);
    body_width + 2.0 * (p.r_bot_x + p.slope_offset) * cs
}

/// Computes the real inner lyric column width from the notch inner width.
pub(crate) fn media_text_box_width_for_inner(inner_width: f32, ui_scale: f32) -> f32 {
    let chrome =
        (MEDIA_BODY_PAD_X * 2.0 + MEDIA_COL_GAP * 2.0 + MEDIA_SIDE_SLOT_WIDTH + MEDIA_COVER_SIZE)
            * ui_scale;
    (inner_width - chrome).floor().max(40.0 * ui_scale)
}

/// Available logical text-column width inside the settled `MediaPlaying` / `MediaPaused` notch.
pub(crate) fn media_text_box_width(ui_scale: f32) -> f32 {
    let settled_inner = (MEDIA_FIXED_WIDTH + 2.0 * 0.55 * NOTCH_SHAPE_PARAMS.r_bot_x) * ui_scale;
    media_text_box_width_for_inner(settled_inner, ui_scale)
}

/// Returns the fixed maximum logical `notch_win` canvas size `(width, height)`.
pub(crate) fn notch_canvas_size() -> (f32, f32) {
    (NOTCH_CANVAS_WIDTH, NOTCH_CANVAS_HEIGHT)
}

/// Pure-black hardware-extension surface background for `notch_win` (AGENT.md 1).
pub(crate) fn notch_surface_bg() -> Hsla {
    black()
}

/// Primary crisp white text color rendered on the pure-black notch surface.
pub(crate) fn notch_text_primary() -> Hsla {
    white()
}

/// Slightly dimmed lyric text color used when media playback is paused.
pub(crate) fn notch_text_paused() -> Hsla {
    rgba(0xC6CCD6FF).into()
}

/// Secondary text color for bilingual translations and subtitles.
pub(crate) fn notch_text_secondary() -> Hsla {
    rgba(0x9BA3B0FF).into()
}

/// Muted text color for timestamps, paused translations, and idle badges.
pub(crate) fn notch_text_muted() -> Hsla {
    rgba(0x6B7280FF).into()
}

/// Active spectrum & playback progress accent color.
pub(crate) fn notch_accent_playing() -> Hsla {
    rgba(0x4ADE80FF).into()
}

/// Frozen dimmed spectrum & progress color while paused.
pub(crate) fn notch_accent_paused() -> Hsla {
    rgba(0x525A66FF).into()
}

/// Resting fill color for dark pill buttons inside expanded notch controls.
pub(crate) fn notch_control_bg() -> Hsla {
    rgba(0xFFFFFF18).into()
}

/// Hover fill color for dark pill buttons inside expanded notch controls.
pub(crate) fn notch_control_hover_bg() -> Hsla {
    rgba(0xFFFFFF2E).into()
}

/// Background track color for the playback progress bar.
pub(crate) fn notch_progress_track() -> Hsla {
    rgba(0xFFFFFF24).into()
}

/// Album artwork placeholder container fill.
pub(crate) fn notch_album_bg() -> Hsla {
    rgba(0x1F242DFF).into()
}

/// Subtle hairline border color around the album artwork placeholder.
pub(crate) fn notch_album_ring() -> Hsla {
    rgba(0xFFFFFF22).into()
}

/// Accent tint for the idle pet and drag-wake drop indicator.
pub(crate) fn notch_pet_accent() -> Hsla {
    rgba(0x38BDF8FF).into()
}

/// Highlighted border color when files hover inside a notch drop slot.
pub(crate) fn notch_drop_border_active() -> Hsla {
    rgba(0x38BDF8CC).into()
}

/// Active fill tint when files hover inside a notch drop slot.
pub(crate) fn notch_drop_fill_active() -> Hsla {
    rgba(0x38BDF824).into()
}

/// Resting subtle surface fill for each rounded drop-hub capsule slot.
pub(crate) fn notch_drop_slot_bg() -> Hsla {
    rgba(0xFFFFFF10).into()
}

/// Resting hairline border color for each rounded drop-hub capsule slot.
pub(crate) fn notch_drop_slot_border() -> Hsla {
    rgba(0xFFFFFF1F).into()
}

/// Sky-blue accent color matching the Always-on-Top window border overlay.
pub(crate) fn notch_pin_accent() -> Hsla {
    rgba(0x38BD_F8FF).into()
}

/// Theme-aware accent tint for pinned sticky notes in sidebar cards, harmonizing with `notch_pin_accent`.
pub(crate) fn sticky_note_accent(is_dark: bool) -> Hsla {
    if is_dark {
        notch_pin_accent()
    } else {
        rgba(0x0284_C7FF).into()
    }
}

/// Soft rose warning tint for elevated/denied window pinning feedback.
pub(crate) fn notch_pin_warning() -> Hsla {
    rgba(0xFB71_85FF).into()
}

/// Soft blue-violet dot tint for active `Working` agent sessions.
pub(crate) fn notch_agent_working() -> Hsla {
    rgba(0x818C_F8FF).into()
}

/// Vivid amber-orange dot tint for `Waiting` (approval required) agent sessions.
pub(crate) fn notch_agent_waiting() -> Hsla {
    rgba(0xF59E_0BFF).into()
}

/// Fresh green dot tint for `Done` agent sessions.
pub(crate) fn notch_agent_done() -> Hsla {
    rgba(0x22C5_5EFF).into()
}

/// Alert red dot tint for `Error` agent sessions.
pub(crate) fn notch_agent_error() -> Hsla {
    rgba(0xEF44_44FF).into()
}

/// Converts a physical/display-anchored dimension to `Pixels`.
pub(crate) fn window_px(value: f32) -> Pixels {
    px(value)
}

#[cfg(test)]
#[path = "../../../tests/app/theme_tests.rs"]
mod tests;
