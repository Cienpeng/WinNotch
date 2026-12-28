use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};

use gpui_kit::{
    App, ClickEvent, FontWeight, Hsla, IntoElement, Pixels, SharedString, Styled as _, Window, div,
    linear_color_stop, linear_gradient, px, transparent_black,
};

use crate::theme::notch_surface_bg;

/// Shared boxed click callback signature used across notch and sidebar interactive views.
pub(crate) type ClickCallback = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Deterministic hash turning string entity IDs into zero-allocation tuple `ElementId` discriminants.
pub(crate) fn stable_id_hash(id: &str) -> usize {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish() as usize
}

/// Caches shaped single-line text width so `shape_line` only runs when text, size, or weight changes.
#[derive(Default)]
pub(crate) struct TextWidthCache {
    text: String,
    font_key: u32,
    weight: FontWeight,
    width: Pixels,
}

impl TextWidthCache {
    /// Clears cached metrics (e.g., when a marquee line is reset or hidden).
    pub(crate) fn clear(&mut self) {
        self.text.clear();
        self.font_key = 0;
        self.weight = FontWeight::default();
        self.width = Pixels::ZERO;
    }

    /// Returns the last measured width in logical pixels.
    pub(crate) fn width_f32(&self) -> f32 {
        self.width.as_f32()
    }

    /// Measures `text` at exact `font_size` (quantized to bit equality) with optional `weight` and `color`.
    pub(crate) fn measure_exact(
        &mut self,
        text: &str,
        font_size: f32,
        weight: Option<FontWeight>,
        color: Hsla,
        window: &Window,
    ) -> Pixels {
        self.measure_with_key(text, font_size, font_size.to_bits(), weight, color, window)
    }

    /// Measures `text` at `font_size` quantized to 0.1 px tenths (avoids re-shaping on tiny float jitter).
    pub(crate) fn measure_tenths(
        &mut self,
        text: &str,
        font_size: f32,
        weight: FontWeight,
        color: Hsla,
        window: &Window,
    ) -> f32 {
        let key = (font_size * 10.0).round().max(1.0) as u32;
        self.measure_with_key(text, font_size, key, Some(weight), color, window)
            .as_f32()
    }

    fn measure_with_key(
        &mut self,
        text: &str,
        font_size: f32,
        font_key: u32,
        weight: Option<FontWeight>,
        color: Hsla,
        window: &Window,
    ) -> Pixels {
        let weight_key = weight.unwrap_or_default();
        if self.text == text && self.font_key == font_key && self.weight == weight_key {
            return self.width;
        }
        let width = if text.is_empty() {
            Pixels::ZERO
        } else {
            let font_px = px(font_size);
            let mut style = window.text_style();
            style.font_size = font_px.into();
            if let Some(w) = weight {
                style.font_weight = w;
            }
            style.color = color;
            let run = style.to_run(text.len());
            window
                .text_system()
                .shape_line(SharedString::from(text.to_owned()), font_px, &[run], None)
                .width()
        };
        self.text.clear();
        self.text.push_str(text);
        self.font_key = font_key;
        self.weight = weight_key;
        self.width = width;
        width
    }
}

/// Renders a horizontal edge fade mask overlaying scrolling notch text viewports.
pub(crate) fn render_notch_edge_mask(left_side: bool, fade_w: f32, alpha: f32) -> impl IntoElement {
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
