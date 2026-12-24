use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{IntoElement, Path, PathBuilder, Pixels, Point, Styled as _, canvas, point, px};

use crate::theme::{
    NotchShapeParams, SPRING_DAMPING, SPRING_MAX_DT, SPRING_SETTLE_POS_EPS, SPRING_SETTLE_VEL_EPS,
    SPRING_STIFFNESS, notch_surface_bg,
};

/// Critically/slightly under-damped spring scalar driving smooth notch morphing.
#[derive(Debug, Clone, Copy)]
struct SpringScalar {
    value: f32,
    velocity: f32,
    target: f32,
}

impl SpringScalar {
    fn new(initial: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
        }
    }

    fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    fn step(&mut self, dt: f32) -> bool {
        if dt <= 0.0 {
            return !self.is_settled();
        }
        let dt = dt.min(SPRING_MAX_DT);
        let displacement = self.target - self.value;
        if displacement.abs() <= SPRING_SETTLE_POS_EPS
            && self.velocity.abs() <= SPRING_SETTLE_VEL_EPS
        {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        let accel = displacement * SPRING_STIFFNESS - self.velocity * SPRING_DAMPING;
        self.velocity += accel * dt;
        self.value += self.velocity * dt;

        let next_disp = self.target - self.value;
        if next_disp.abs() <= SPRING_SETTLE_POS_EPS && self.velocity.abs() <= SPRING_SETTLE_VEL_EPS
        {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        true
    }

    fn is_settled(&self) -> bool {
        (self.target - self.value).abs() <= SPRING_SETTLE_POS_EPS
            && self.velocity.abs() <= SPRING_SETTLE_VEL_EPS
    }
}

/// Two-axis spring interpolating logical notch bottom flat body width and height.
#[derive(Debug, Clone, Copy)]
pub(super) struct NotchSpring {
    width: SpringScalar,
    height: SpringScalar,
}

impl NotchSpring {
    /// Initializes a settled spring at the given dimensions.
    pub(super) fn new(width: f32, height: f32) -> Self {
        Self {
            width: SpringScalar::new(width),
            height: SpringScalar::new(height),
        }
    }

    /// Sets the desired target dimensions without snapping current progress.
    pub(super) fn set_target(&mut self, width: f32, height: f32) {
        self.width.set_target(width);
        self.height.set_target(height);
    }

    /// Advances the spring simulation by `dt` seconds; returns `true` while still moving.
    pub(super) fn step(&mut self, dt: f32) -> bool {
        let w_moving = self.width.step(dt);
        let h_moving = self.height.step(dt);
        w_moving || h_moving
    }

    /// Returns `true` when both spring axes have settled at target.
    pub(super) fn is_settled(&self) -> bool {
        self.width.is_settled() && self.height.is_settled()
    }

    pub(super) fn width(&self) -> f32 {
        self.width.value.max(0.0)
    }

    pub(super) fn height(&self) -> f32 {
        self.height.value.max(0.0)
    }
}

/// Resolved adaptive geometry clamped within the available viewport canvas width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ResolvedNotchGeometry {
    pub(super) body_width: f32,
    pub(super) height: f32,
    pub(super) rtx: f32,
    pub(super) rty: f32,
    pub(super) rbx: f32,
    pub(super) rby: f32,
    pub(super) slope: f32,
    pub(super) wall_h: f32,
    pub(super) top_width: f32,
    pub(super) content_pad_x: f32,
}

impl ResolvedNotchGeometry {
    /// Returns the solid black body + sloped-wall width excluding the outward `rtx` top-flare overhang.
    pub(super) fn hit_width(self) -> f32 {
        self.body_width + 2.0 * (self.rbx + self.slope)
    }
}

/// Per-frame geometric inputs for rendering the pure-black G1-continuous notch path.
#[derive(Debug, Clone, Copy)]
pub(super) struct NotchShapeInput {
    pub(super) body_width: f32,
    pub(super) height: f32,
    pub(super) ui_scale: f32,
    pub(super) params: NotchShapeParams,
}

impl NotchShapeInput {
    /// Resolves adaptive corner radii, slope, wall height, top width, and safe content padding.
    pub(super) fn resolved_geometry(self, canvas_width: f32) -> Option<ResolvedNotchGeometry> {
        if self.height < 0.5 || self.body_width < 1.0 || canvas_width < 4.0 {
            return None;
        }
        let p = self.params;
        let body_w = self.body_width.min(canvas_width);
        let base_h = (p.base_height * self.ui_scale).max(0.001);
        let raw_cs = self.ui_scale * (self.height / base_h).clamp(0.0, 1.0);
        let raw_side = (p.r_bot_x + p.slope_offset + p.r_top_x) * raw_cs;
        let max_side = ((canvas_width - body_w) * 0.5).max(0.0);
        let corner_scale = if raw_side > max_side && raw_side > 0.001 {
            raw_cs * (max_side / raw_side)
        } else {
            raw_cs
        };

        let rtx = p.r_top_x * corner_scale;
        let rty = p.r_top_y * corner_scale;
        let rbx = p.r_bot_x * corner_scale;
        let rby = p.r_bot_y * corner_scale;
        let slope = p.slope_offset * corner_scale;
        let wall_h = (self.height - rty - rby).max(0.0);
        let top_width = body_w + 2.0 * (rbx + slope + rtx);
        let content_pad_x = rbx * 0.45 + slope + rtx;

        Some(ResolvedNotchGeometry {
            body_width: body_w,
            height: self.height,
            rtx,
            rty,
            rbx,
            rby,
            slope,
            wall_h,
            top_width,
            content_pad_x,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NotchPathKey {
    origin_x_bits: u32,
    origin_y_bits: u32,
    canvas_w_bits: u32,
    body_width_bits: u32,
    height_bits: u32,
    ui_scale_bits: u32,
}

impl NotchPathKey {
    fn new(origin_x: f32, origin_y: f32, canvas_w: f32, input: NotchShapeInput) -> Self {
        Self {
            origin_x_bits: origin_x.to_bits(),
            origin_y_bits: origin_y.to_bits(),
            canvas_w_bits: canvas_w.to_bits(),
            body_width_bits: input.body_width.to_bits(),
            height_bits: input.height.to_bits(),
            ui_scale_bits: input.ui_scale.to_bits(),
        }
    }
}

/// Caches the subdivided G1-continuous notch Bezier [`Path`] across static-geometry frames.
#[derive(Default)]
pub(super) struct NotchShapeCache {
    key: Option<NotchPathKey>,
    path: Option<Path>,
}

/// Renders the pure-black hardware notch anchored flush at `y = 0` with G1-continuous Beziers.
pub(super) fn render_notch_shape(
    input: NotchShapeInput,
    cache: Rc<RefCell<NotchShapeCache>>,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let canvas_w = bounds.size.width.as_f32();
            let origin_x = bounds.origin.x.as_f32();
            let origin_y = bounds.origin.y.as_f32();
            let key = NotchPathKey::new(origin_x, origin_y, canvas_w, input);

            let mut cache_ref = cache.borrow_mut();
            if cache_ref.key != Some(key) {
                cache_ref.key = Some(key);
                cache_ref.path = build_notch_path(origin_x, origin_y, canvas_w, input);
            }
            if let Some(path) = cache_ref.path.clone() {
                window.paint_path(path, notch_surface_bg());
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn build_notch_path(
    origin_x: f32,
    top: f32,
    canvas_w: f32,
    input: NotchShapeInput,
) -> Option<Path> {
    let g = input.resolved_geometry(canvas_w)?;
    let p = input.params;
    let cx = origin_x + canvas_w * 0.5;
    let bottom = top + g.height;
    let half = g.body_width * 0.5;
    let mx = |x: f32| 2.0 * cx - x;

    let x_bot_r = cx + half;
    let x_wall_bot_r = x_bot_r + g.rbx;
    let x_wall_top_r = x_wall_bot_r + g.slope;
    let x_top_r = x_wall_top_r + g.rtx;
    let y_wall_top = top + g.rty;
    let y_wall_bot = bottom - g.rby;

    let (ux, uy) = if g.wall_h > 0.001 {
        let len = (-g.slope).hypot(g.wall_h);
        (-g.slope / len, g.wall_h / len)
    } else {
        (0.0, 1.0)
    };

    let rt_cp1 = (x_top_r - g.rtx * p.k_top_1, top);
    let rt_cp2 = (
        x_wall_top_r - ux * (g.rty * p.k_top_2),
        y_wall_top - uy * (g.rty * p.k_top_2),
    );
    let rb_cp1 = (
        x_wall_bot_r + ux * (g.rby * p.k_bot_1),
        y_wall_bot + uy * (g.rby * p.k_bot_1),
    );
    let rb_cp2 = (x_bot_r + g.rbx * p.k_bot_2, bottom);

    let mut builder = PathBuilder::fill();
    builder.move_to(pt(mx(x_top_r), top));
    builder.line_to(pt(x_top_r, top));
    builder.cubic_bezier_to(
        pt(x_wall_top_r, y_wall_top),
        pt(rt_cp1.0, rt_cp1.1),
        pt(rt_cp2.0, rt_cp2.1),
    );
    builder.line_to(pt(x_wall_bot_r, y_wall_bot));
    builder.cubic_bezier_to(
        pt(x_bot_r, bottom),
        pt(rb_cp1.0, rb_cp1.1),
        pt(rb_cp2.0, rb_cp2.1),
    );
    builder.line_to(pt(mx(x_bot_r), bottom));
    builder.cubic_bezier_to(
        pt(mx(x_wall_bot_r), y_wall_bot),
        pt(mx(rb_cp2.0), rb_cp2.1),
        pt(mx(rb_cp1.0), rb_cp1.1),
    );
    builder.line_to(pt(mx(x_wall_top_r), y_wall_top));
    builder.cubic_bezier_to(
        pt(mx(x_top_r), top),
        pt(mx(rt_cp2.0), rt_cp2.1),
        pt(mx(rt_cp1.0), rt_cp1.1),
    );
    builder.close();
    builder.build().ok()
}

fn pt(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

#[cfg(test)]
#[path = "../../../../../tests/app/ui/notch/shape_tests.rs"]
mod tests;
