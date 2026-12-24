use std::time::Instant;

use gpui_kit::{FontWeight, SharedString, Window, px};

use crate::theme::{
    MEDIA_ORIG_FONT_SIZE, MEDIA_ORIG_FONT_WEIGHT, MEDIA_TRANS_FONT_SIZE, MEDIA_TRANS_FONT_WEIGHT,
    notch_text_primary,
};

const LEAD_PAUSE_SECS: f32 = 0.8;
const RESERVE_MS: u64 = 1_400;
const MIN_SPEED_PX_S: f32 = 30.0;
const MAX_SPEED_PX_S: f32 = 65.0;
const DEFAULT_SPEED_PX_S: f32 = 42.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct MarqueeLayout {
    pub(super) needs_scroll: bool,
    pub(super) overflow_x: f32,
    pub(super) offset_x: f32,
    pub(super) is_animating: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct MarqueeFrame {
    pub(super) box_w: f32,
    pub(super) original: MarqueeLayout,
    pub(super) translation: MarqueeLayout,
}

impl MarqueeFrame {
    pub(super) fn needs_animation(self) -> bool {
        self.original.is_animating || self.translation.is_animating
    }
}

#[derive(Clone, Copy)]
struct StepCtx {
    box_w: f32,
    line_duration_ms: Option<u64>,
    ui_scale: f32,
    step_dt: f32,
    playing: bool,
}

#[derive(Default)]
struct MarqueeLineState {
    text: String,
    font_tenths: u32,
    weight: FontWeight,
    text_w: f32,
    overflow_x: f32,
    needs_scroll: bool,
    elapsed_secs: f32,
    offset_x: f32,
    is_animating: bool,
}

impl MarqueeLineState {
    fn reset_scroll(&mut self) {
        self.elapsed_secs = 0.0;
        self.offset_x = 0.0;
        self.is_animating = false;
    }

    fn clear(&mut self) {
        *self = Self::default();
    }

    fn measure_width(
        &mut self,
        text: &str,
        font_size: f32,
        weight: FontWeight,
        window: &Window,
    ) -> f32 {
        let tenths = (font_size * 10.0).round().max(1.0) as u32;
        if self.text == text && self.font_tenths == tenths && self.weight == weight {
            return self.text_w;
        }
        let width = if text.is_empty() {
            0.0
        } else {
            let mut style = window.text_style();
            style.font_weight = weight;
            style.color = notch_text_primary();
            let run = style.to_run(text.len());
            window
                .text_system()
                .shape_line(
                    SharedString::from(text.to_owned()),
                    px(font_size),
                    &[run],
                    None,
                )
                .width()
                .as_f32()
                .ceil()
        };
        self.text.clear();
        self.text.push_str(text);
        self.font_tenths = tenths;
        self.weight = weight;
        self.text_w = width;
        width
    }

    fn update(
        &mut self,
        text: &str,
        font_size: f32,
        weight: FontWeight,
        ctx: StepCtx,
        window: &Window,
    ) -> MarqueeLayout {
        let text_w = self.measure_width(text, font_size, weight, window);
        let overflow_x = (text_w - ctx.box_w).max(0.0);
        self.overflow_x = overflow_x;
        self.needs_scroll = ctx.box_w > 1.0 && overflow_x > 1.0;
        if ctx.playing && self.needs_scroll && ctx.step_dt > 0.0 {
            self.elapsed_secs += ctx.step_dt;
        }
        let layout = compute_marquee_layout(
            text_w,
            ctx.box_w,
            ctx.line_duration_ms,
            self.elapsed_secs,
            ctx.ui_scale,
            ctx.playing,
        );
        self.offset_x = layout.offset_x;
        self.is_animating = layout.is_animating;
        layout
    }
}

/// Independent dual-line marquee state (`original` + `translation`) for `NotchView`.
#[derive(Default)]
pub(super) struct LyricMarqueeState {
    line_key: String,
    last_tick_at: Option<Instant>,
    original: MarqueeLineState,
    translation: MarqueeLineState,
}

impl LyricMarqueeState {
    /// Clears cached lyric line metrics and scroll offsets when media display is hidden or disabled.
    pub(super) fn clear(&mut self) {
        self.line_key.clear();
        self.last_tick_at = None;
        self.original.clear();
        self.translation.clear();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn update(
        &mut self,
        line_key: &str,
        primary_text: &str,
        secondary_text: Option<&str>,
        line_duration_ms: Option<u64>,
        box_w: f32,
        ui_scale: f32,
        now: Instant,
        playing: bool,
        window: &Window,
    ) -> MarqueeFrame {
        let line_changed = self.line_key != line_key;
        let step_dt = if line_changed {
            self.line_key.clear();
            self.line_key.push_str(line_key);
            self.original.reset_scroll();
            self.translation.reset_scroll();
            0.0
        } else if playing {
            self.last_tick_at
                .map_or(0.0, |prev| {
                    now.saturating_duration_since(prev).as_secs_f32()
                })
                .min(0.1)
        } else {
            0.0
        };
        self.last_tick_at = Some(now);

        let ctx = StepCtx {
            box_w,
            line_duration_ms,
            ui_scale,
            step_dt,
            playing,
        };
        let orig_layout = self.original.update(
            primary_text,
            MEDIA_ORIG_FONT_SIZE * ui_scale,
            MEDIA_ORIG_FONT_WEIGHT,
            ctx,
            window,
        );
        let trans_layout = match secondary_text.map(str::trim).filter(|s| !s.is_empty()) {
            Some(sec) => self.translation.update(
                sec,
                MEDIA_TRANS_FONT_SIZE * ui_scale,
                MEDIA_TRANS_FONT_WEIGHT,
                ctx,
                window,
            ),
            None => {
                self.translation.clear();
                MarqueeLayout::default()
            }
        };

        if line_changed {
            tracing::debug!(
                line_key = %self.line_key,
                box_w = box_w.round(),
                orig_w = self.original.text_w.round(),
                orig_scroll = orig_layout.needs_scroll,
                trans_w = self.translation.text_w.round(),
                trans_scroll = trans_layout.needs_scroll,
                "[notch-ui] marquee line metrics"
            );
        }

        MarqueeFrame {
            box_w,
            original: orig_layout,
            translation: trans_layout,
        }
    }
}

pub(super) fn compute_marquee_layout(
    text_w: f32,
    box_w: f32,
    line_duration_ms: Option<u64>,
    elapsed_secs: f32,
    ui_scale: f32,
    playing: bool,
) -> MarqueeLayout {
    let overflow_x = (text_w - box_w).max(0.0);
    if box_w <= 1.0 || overflow_x <= 1.0 {
        return MarqueeLayout::default();
    }
    let (min_v, max_v, def_v) = (
        MIN_SPEED_PX_S * ui_scale,
        MAX_SPEED_PX_S * ui_scale,
        DEFAULT_SPEED_PX_S * ui_scale,
    );
    let speed = line_duration_ms
        .and_then(|d| d.checked_sub(RESERVE_MS))
        .filter(|&ms| ms >= 400)
        .map_or(def_v, |ms| {
            (overflow_x / (ms as f32 / 1000.0)).clamp(min_v, max_v)
        });

    let travel = ((elapsed_secs - LEAD_PAUSE_SECS).max(0.0) * speed).min(overflow_x);
    MarqueeLayout {
        needs_scroll: true,
        overflow_x,
        offset_x: travel,
        is_animating: playing && travel < overflow_x,
    }
}

pub(super) fn sanitize_single_line(text: &str) -> String {
    if text.contains(['\r', '\n']) {
        text.replace(['\r', '\n'], " ")
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
#[path = "../../../../../tests/app/ui/notch/marquee_tests.rs"]
mod tests;
