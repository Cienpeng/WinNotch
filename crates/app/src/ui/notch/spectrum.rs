use gpui_kit::{IntoElement, ParentElement as _, Styled as _, div, px};

use crate::theme::{MEDIA_SIDE_SLOT_WIDTH, notch_accent_paused, notch_accent_playing};

const BAR_COUNT: usize = 5;
const MIN_BAR_HEIGHT: f32 = 4.5;
const MAX_BAR_HEIGHT: f32 = 20.0;
const PAUSED_HEIGHTS: [f32; BAR_COUNT] = [5.5, 10.0, 6.5, 12.0, 5.5];
const BAR_FREQS: [f32; BAR_COUNT] = [5.2, 6.8, 4.5, 7.3, 5.9];
const BAR_PHASES: [f32; BAR_COUNT] = [0.0, 1.1, 2.3, 3.7, 4.9];

/// Computes normalized baseline bar heights for the 5-band notch audio spectrum.
pub(super) fn bar_heights(phase_secs: f32, playing: bool) -> [f32; BAR_COUNT] {
    if !playing {
        return PAUSED_HEIGHTS;
    }
    let mut heights = [MIN_BAR_HEIGHT; BAR_COUNT];
    for i in 0..BAR_COUNT {
        let primary = ((phase_secs * BAR_FREQS[i] + BAR_PHASES[i]).sin() * 0.5) + 0.5;
        let harmonic =
            ((phase_secs * (BAR_FREQS[i] * 0.53) + BAR_PHASES[i] * 1.7).cos() * 0.5) + 0.5;
        let energy = (primary * 0.68 + harmonic * 0.32).clamp(0.0, 1.0);
        heights[i] = MIN_BAR_HEIGHT + energy * (MAX_BAR_HEIGHT - MIN_BAR_HEIGHT);
    }
    heights
}

/// Renders the compact 5-bar equalizer indicator scaled by `ui_scale`.
pub(super) fn render_spectrum(phase_secs: f32, playing: bool, ui_scale: f32) -> impl IntoElement {
    let color = if playing {
        notch_accent_playing()
    } else {
        notch_accent_paused()
    };
    let heights = bar_heights(phase_secs, playing);

    let mut row = div()
        .w(px(MEDIA_SIDE_SLOT_WIDTH * ui_scale))
        .h(px(22.0 * ui_scale))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(3.0 * ui_scale))
        .flex_shrink_0();

    for bar_h in heights {
        row = row.child(
            div()
                .w(px(3.0 * ui_scale))
                .h(px(bar_h * ui_scale))
                .rounded_full()
                .bg(color),
        );
    }

    row
}

#[cfg(test)]
#[path = "../../../../../tests/app/ui/notch/spectrum_tests.rs"]
mod tests;
