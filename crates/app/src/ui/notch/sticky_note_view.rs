use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::{
    AsyncApp, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Task, Window, div,
    linear_color_stop, linear_gradient, px, rgba, svg, transparent_black,
};
use sticky_note::StickyNote;

use crate::theme::{
    NOTCH_SHAPE_PARAMS, PET_NOTCH_SIZE, STICKY_NOTE_SIZE, notch_pin_accent, notch_surface_bg,
    notch_text_muted, notch_text_primary,
};

use super::NotchView;
use super::controls::ClickCallback;
use super::idle_view::{PetSlotProps, render_clickable_pet};
use super::marquee::sanitize_single_line;

/// Target frame interval for sticky-note marquee scrolling (~30 FPS for smoothness + low power).
const STICKY_MARQUEE_FRAME_INTERVAL: Duration = Duration::from_millis(33);
/// Pause duration at the start (`offset == 0.0`) of each loop cycle (`1.2s~1.5s`).
const START_PAUSE_SECS: f32 = 1.35;
/// Uniform leftward scroll speed (logical px/s at `1.0x` scale, within `28~36 px/s`).
const SCROLL_SPEED_PX_S: f32 = 32.0;
/// Fixed horizontal gap between the two duplicated text copies in seamless loop mode.
const MARQUEE_GAP_PX: f32 = 40.0;
const STICKY_FONT_SIZE: f32 = 12.2;
const STICKY_LINE_HEIGHT: f32 = 17.0;
const STICKY_FONT_WEIGHT: FontWeight = FontWeight::MEDIUM;
const FADE_EDGE_WIDTH: f32 = 12.0;

/// Parameters controlling a single sticky-note marquee layout and timer sync step.
#[derive(Debug, Clone, Copy)]
pub(super) struct StickyUpdateParams {
    pub(super) visible: bool,
    pub(super) hovered: bool,
    pub(super) paused: bool,
    pub(super) box_w: f32,
    pub(super) ui_scale: f32,
    pub(super) now: Instant,
}

/// Snapshot passed into `render_sticky_note_bar` (owned `SharedString` avoids borrowing `NotchView`).
#[derive(Debug, Clone)]
pub(super) struct StickyMarqueeFrame {
    pub(super) text: SharedString,
    pub(super) box_w: f32,
    pub(super) cycle_w: f32,
    pub(super) offset_x: f32,
    pub(super) needs_scroll: bool,
    pub(super) hovered: bool,
}

/// Computes the exact fixed viewport width for the sticky-note text column inside the notch.
pub(super) fn sticky_note_text_box_width(inner_w: f32, pet_enabled: bool, ui_scale: f32) -> f32 {
    let settled_inner = (STICKY_NOTE_SIZE.0 + 2.0 * 0.55 * NOTCH_SHAPE_PARAMS.r_bot_x) * ui_scale;
    let effective_inner = inner_w.min(settled_inner);
    let pet_chrome = if pet_enabled {
        (PET_NOTCH_SIZE - 2.0) + 8.0
    } else {
        0.0
    };
    let chrome = (12.0 * 2.0 + pet_chrome + 8.0 * 2.0 + 13.0 + 6.0 + 16.0 + 4.0) * ui_scale;
    (effective_inner - chrome).floor().max(60.0 * ui_scale)
}

/// Pure single-direction seamless loop calculation with a pause at `offset == 0.0`.
///
/// Each cycle lasts `START_PAUSE_SECS + cycle_w / speed`, where `cycle_w = text_w + gap`.
/// Once `offset` reaches `>= cycle_w`, it wraps back to `0.0` so the second copy aligns
/// seamlessly with the start position and pauses again.
pub(super) fn compute_sticky_marquee_offset(cycle_w: f32, elapsed_secs: f32, ui_scale: f32) -> f32 {
    if cycle_w <= 1.0 {
        return 0.0;
    }
    let speed = (SCROLL_SPEED_PX_S * ui_scale).max(1.0);
    let travel_secs = cycle_w / speed;
    let cycle_secs = START_PAUSE_SECS + travel_secs;
    let t = elapsed_secs.max(0.0).rem_euclid(cycle_secs);
    if t < START_PAUSE_SECS {
        0.0
    } else {
        let offset = (t - START_PAUSE_SECS) * speed;
        if offset >= cycle_w { 0.0 } else { offset }
    }
}

/// Owns the active pinned sticky note snapshot and its on-demand ~30fps marquee timer.
#[derive(Default)]
pub(super) struct StickyNoteNotchState {
    active: Option<StickyNote>,
    single_line_text: String,
    measured_text: String,
    measured_font_tenths: u32,
    measured_text_w: f32,
    box_w: f32,
    cycle_w: f32,
    offset_x: f32,
    needs_scroll: bool,
    elapsed_secs: f32,
    last_tick_at: Option<Instant>,
    _scroll_task: Option<Task<()>>,
}

impl StickyNoteNotchState {
    pub(super) fn new(active: Option<StickyNote>) -> Self {
        let mut state = Self::default();
        state.set_active(active);
        state
    }

    pub(super) fn active(&self) -> Option<&StickyNote> {
        self.active.as_ref()
    }

    pub(super) fn set_active(&mut self, next: Option<StickyNote>) {
        let changed = self.active.as_ref().map(|n| (n.id(), n.text()))
            != next.as_ref().map(|n| (n.id(), n.text()));
        self.active = next;
        if changed {
            self.single_line_text = self
                .active
                .as_ref()
                .map(|n| sanitize_single_line(n.text()))
                .unwrap_or_default();
            self.elapsed_secs = 0.0;
            self.offset_x = 0.0;
            self.cycle_w = 0.0;
            self.needs_scroll = false;
            self.last_tick_at = None;
            self._scroll_task = None;
        }
    }

    /// Cancels any active marquee timer immediately (zero background wakeups).
    pub(super) fn stop_timer(&mut self) {
        self._scroll_task = None;
        self.last_tick_at = None;
    }

    /// Measures text width, updates marquee offset if animating, and manages the ~30fps timer.
    pub(super) fn update_and_sync_timer(
        &mut self,
        params: StickyUpdateParams,
        window: &Window,
        cx: &mut Context<NotchView>,
    ) -> Option<StickyMarqueeFrame> {
        let StickyUpdateParams {
            visible,
            hovered,
            paused,
            box_w,
            ui_scale,
            now,
        } = params;
        if !visible || self.active.is_none() {
            self.stop_timer();
            return None;
        }

        let font_size = STICKY_FONT_SIZE * ui_scale;
        let text_w = self.measure_width(font_size, window);
        let overflow_x = (text_w - box_w).max(0.0);
        let cycle_w = text_w + MARQUEE_GAP_PX * ui_scale;
        self.box_w = box_w;
        self.cycle_w = cycle_w;
        self.needs_scroll = box_w > 1.0 && overflow_x > 1.0;

        if !self.needs_scroll {
            self.elapsed_secs = 0.0;
            self.offset_x = 0.0;
            self.stop_timer();
        } else if hovered || paused {
            self.stop_timer();
            self.offset_x = compute_sticky_marquee_offset(cycle_w, self.elapsed_secs, ui_scale);
        } else {
            let speed = (SCROLL_SPEED_PX_S * ui_scale).max(1.0);
            let cycle_secs = START_PAUSE_SECS + cycle_w / speed;
            if let Some(prev) = self.last_tick_at {
                // Allow a single long sleep across the stationary start pause without clamping
                // it down to 100ms, while keeping active scroll frame deltas tightly bounded.
                let max_dt = if self.elapsed_secs < START_PAUSE_SECS {
                    START_PAUSE_SECS + 0.1
                } else {
                    0.1
                };
                let dt = now.saturating_duration_since(prev).as_secs_f32().min(max_dt);
                self.elapsed_secs = (self.elapsed_secs + dt).rem_euclid(cycle_secs);
            }
            self.last_tick_at = Some(now);
            self.offset_x = compute_sticky_marquee_offset(cycle_w, self.elapsed_secs, ui_scale);
            let next_delay = if self.elapsed_secs < START_PAUSE_SECS {
                Duration::from_secs_f32((START_PAUSE_SECS - self.elapsed_secs).max(0.033))
            } else {
                STICKY_MARQUEE_FRAME_INTERVAL
            };
            self.schedule_next_tick(next_delay, cx);
        }

        Some(StickyMarqueeFrame {
            text: SharedString::from(self.single_line_text.clone()),
            box_w,
            cycle_w,
            offset_x: self.offset_x,
            needs_scroll: self.needs_scroll,
            hovered,
        })
    }

    pub(super) fn on_timer_tick(&mut self) -> bool {
        self._scroll_task = None;
        if self.active.is_none() || !self.needs_scroll {
            self.last_tick_at = None;
            return false;
        }
        true
    }

    fn schedule_next_tick(&mut self, delay: Duration, cx: &mut Context<NotchView>) {
        if self._scroll_task.is_some() {
            return;
        }
        self._scroll_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |view, cx| {
                if view.sticky_note_tick() {
                    cx.notify();
                }
            });
        }));
    }

    fn measure_width(&mut self, font_size: f32, window: &Window) -> f32 {
        let tenths = (font_size * 10.0).round().max(1.0) as u32;
        if self.measured_text == self.single_line_text && self.measured_font_tenths == tenths {
            return self.measured_text_w;
        }
        let width = if self.single_line_text.is_empty() {
            0.0
        } else {
            let mut style = window.text_style();
            style.font_weight = STICKY_FONT_WEIGHT;
            style.color = notch_text_primary();
            let run = style.to_run(self.single_line_text.len());
            window
                .text_system()
                .shape_line(
                    SharedString::from(self.single_line_text.clone()),
                    px(font_size),
                    &[run],
                    None,
                )
                .width()
                .as_f32()
        };
        self.measured_text.clear();
        self.measured_text.push_str(&self.single_line_text);
        self.measured_font_tenths = tenths;
        self.measured_text_w = width;
        width
    }
}

/// Renders the fixed-viewport sticky-note bar with on-demand horizontal marquee and click-to-unpin.
pub(super) fn render_sticky_note_bar(
    frame: StickyMarqueeFrame,
    pet: PetSlotProps<'_>,
    ui_scale: f32,
    on_pet_click: impl FnOnce() -> ClickCallback,
    on_unpin: ClickCallback,
) -> impl IntoElement {
    let mut row = div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0 * ui_scale))
        .px(px(12.0 * ui_scale))
        .pt(px(2.0 * ui_scale))
        .pb(px(3.0 * ui_scale));

    if pet.enabled {
        row = row.child(render_clickable_pet(
            "sticky-note-pet",
            pet,
            (PET_NOTCH_SIZE - 2.0) * ui_scale,
            on_pet_click(),
        ));
    }

    let line_h = STICKY_LINE_HEIGHT * ui_scale;
    let make_label = |text: SharedString| {
        div()
            .whitespace_nowrap()
            .text_size(px(STICKY_FONT_SIZE * ui_scale))
            .line_height(px(line_h))
            .font_weight(STICKY_FONT_WEIGHT)
            .text_color(notch_text_primary())
            .child(text)
    };

    let mut viewport = div()
        .relative()
        .w(px(frame.box_w))
        .h(px(line_h))
        .flex_shrink_0()
        .overflow_hidden()
        .flex()
        .items_center();

    if !frame.needs_scroll {
        viewport = viewport.justify_center().child(make_label(frame.text));
    } else {
        let fade_w = (FADE_EDGE_WIDTH * ui_scale).min(frame.box_w * 0.2);
        let left_alpha = (frame.offset_x / 8.0)
            .min((frame.cycle_w - frame.offset_x) / 8.0)
            .clamp(0.0, 1.0);
        viewport = viewport
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(-frame.offset_x))
                    .flex()
                    .items_center()
                    .child(make_label(frame.text.clone())),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(frame.cycle_w - frame.offset_x))
                    .flex()
                    .items_center()
                    .child(make_label(frame.text)),
            );
        if left_alpha > 0.01 {
            viewport = viewport.child(render_edge_mask(true, fade_w, left_alpha));
        }
        viewport = viewport.child(render_edge_mask(false, fade_w, 1.0));
    }

    let unpin_icon_color = if frame.hovered {
        notch_text_primary().opacity(0.85)
    } else {
        notch_text_muted().opacity(0.32)
    };

    let pill = div()
        .id("sticky-note-unpin")
        .flex_shrink_0()
        .h(px(26.0 * ui_scale))
        .cursor_pointer()
        .rounded_full()
        .px(px(8.0 * ui_scale))
        .bg(if frame.hovered {
            rgba(0xFFFFFF18)
        } else {
            rgba(0x00000000)
        })
        .hover(|s| s.bg(rgba(0xFFFFFF24)))
        .flex()
        .items_center()
        .gap(px(5.0 * ui_scale))
        .on_click(on_unpin)
        .child(
            svg()
                .path(IconName::Pin.path())
                .size(px(12.5 * ui_scale))
                .flex_shrink_0()
                .text_color(notch_pin_accent()),
        )
        .child(viewport)
        .child(
            div()
                .w(px(16.0 * ui_scale))
                .h(px(16.0 * ui_scale))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    svg()
                        .path(IconName::PinOff.path())
                        .size(px(11.5 * ui_scale))
                        .text_color(unpin_icon_color),
                ),
        );

    row.child(pill)
}

fn render_edge_mask(left_side: bool, fade_w: f32, alpha: f32) -> impl IntoElement {
    let bg = notch_surface_bg().opacity(alpha);
    let (c0, c1) = if left_side {
        (bg, transparent_black())
    } else {
        (transparent_black(), bg)
    };
    let mask = div()
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(fade_w))
        .bg(linear_gradient(
            90.0,
            linear_color_stop(c0, 0.0),
            linear_color_stop(c1, 1.0),
        ));
    if left_side {
        mask.left_0()
    } else {
        mask.right_0()
    }
}

#[cfg(test)]
#[path = "../../../../../tests/app/ui/notch/sticky_note_view_tests.rs"]
mod tests;
