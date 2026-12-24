use pin_window::BorderStyle;

use crate::PhysicalRect;

/// Computes the physical screen rect of the hollow border overlay window.
///
/// Normal windows expand outward so the border hugs the frame without obscuring controls;
/// maximized windows keep the exact work-area rect and stroke strictly inset.
pub(crate) fn compute_overlay_rect(
    window_rect: PhysicalRect,
    maximized: bool,
    thickness_logical: f32,
    dpi_scale: f32,
) -> PhysicalRect {
    if maximized {
        return window_rect;
    }
    let scale = dpi_scale.clamp(1.0, 4.0);
    let pad = (thickness_logical * scale).ceil().max(1.0) as i32;
    PhysicalRect::new(
        window_rect.x - pad,
        window_rect.y - pad,
        window_rect.width.saturating_add(pad * 2),
        window_rect.height.saturating_add(pad * 2),
    )
}

/// Geometry of one edge strip inside a 4-strip layered border overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BorderStripLayout {
    /// Local pixel offset `(x, y)` inside the full overlay rect.
    pub(crate) offset_x: i32,
    pub(crate) offset_y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// Computes non-overlapping top/bottom/left/right strip rects preserving exact rounded corners.
///
/// On a 4K window this reduces DWM layered bitmap VRAM from ~33 MB to <0.5 MB.
pub(crate) fn compute_border_strips(
    width: u32,
    height: u32,
    style: BorderStyle,
    dpi_scale: f32,
    maximized: bool,
) -> [Option<BorderStripLayout>; 4] {
    if width < 1 || height < 1 {
        return [None, None, None, None];
    }
    let params = BorderParams::new(width, height, style, dpi_scale, maximized);
    let cap_h = (params.outer_r.max(params.thickness) + 2.0).ceil().max(1.0) as u32;
    let side_w = (params.thickness + 1.0).ceil().clamp(1.0, width as f32) as u32;

    if height <= cap_h.saturating_mul(2) {
        return [
            Some(BorderStripLayout {
                offset_x: 0,
                offset_y: 0,
                width,
                height,
            }),
            None,
            None,
            None,
        ];
    }

    let mid_h = height - cap_h * 2;
    let top = Some(BorderStripLayout {
        offset_x: 0,
        offset_y: 0,
        width,
        height: cap_h,
    });
    let bottom = Some(BorderStripLayout {
        offset_x: 0,
        offset_y: (height - cap_h) as i32,
        width,
        height: cap_h,
    });
    let left = Some(BorderStripLayout {
        offset_x: 0,
        offset_y: cap_h as i32,
        width: side_w,
        height: mid_h,
    });
    let right = (width > side_w).then_some(BorderStripLayout {
        offset_x: (width - side_w) as i32,
        offset_y: cap_h as i32,
        width: side_w,
        height: mid_h,
    });
    [top, bottom, left, right]
}

struct BorderParams {
    hw: f32,
    hh: f32,
    inner_hw: f32,
    inner_hh: f32,
    thickness: f32,
    outer_r: f32,
    inner_r: f32,
    opacity: f32,
    rf: f32,
    gf: f32,
    bf: f32,
}

impl BorderParams {
    fn new(width: u32, height: u32, style: BorderStyle, dpi_scale: f32, maximized: bool) -> Self {
        let scale = dpi_scale.clamp(1.0, 4.0);
        let thickness = (style.clamped_thickness() * scale).clamp(1.0, 16.0);
        let opacity = style.clamped_opacity();
        let (outer_r, inner_r) = if maximized {
            (0.0, 0.0)
        } else {
            let inner = (style.corner_radius_px.max(0.0) * scale)
                .min(width as f32 * 0.5)
                .min(height as f32 * 0.5);
            let outer = (inner + thickness)
                .min(width as f32 * 0.5)
                .min(height as f32 * 0.5);
            (outer, inner)
        };
        let hw = width as f32 * 0.5;
        let hh = height as f32 * 0.5;
        let inner_hw = (hw - thickness).max(0.0);
        let inner_hh = (hh - thickness).max(0.0);
        let [r_raw, g_raw, b_raw] = style.color_rgb;
        Self {
            hw,
            hh,
            inner_hw,
            inner_hh,
            thickness,
            outer_r,
            inner_r,
            opacity,
            rf: r_raw as f32,
            gf: g_raw as f32,
            bf: b_raw as f32,
        }
    }

    #[inline]
    fn shade_pixel(&self, global_x: u32, global_y: u32) -> [u8; 4] {
        let px = global_x as f32 + 0.5 - self.hw;
        let py = global_y as f32 + 0.5 - self.hh;
        let d_out = rounded_rect_sdf(px, py, self.hw, self.hh, self.outer_r);
        let d_in = rounded_rect_sdf(px, py, self.inner_hw, self.inner_hh, self.inner_r);
        let cov_out = (0.5 - d_out).clamp(0.0, 1.0);
        let cov_in = (0.5 + d_in).clamp(0.0, 1.0);
        let alpha_f = cov_out * cov_in * self.opacity;
        if alpha_f <= 0.002 {
            return [0, 0, 0, 0];
        }
        let a = (alpha_f * 255.0).round().clamp(0.0, 255.0) as u8;
        let b = (self.bf * alpha_f).round().clamp(0.0, a as f32) as u8;
        let g = (self.gf * alpha_f).round().clamp(0.0, a as f32) as u8;
        let r = (self.rf * alpha_f).round().clamp(0.0, a as f32) as u8;
        [b, g, r, a]
    }
}

/// Rasterizes one strip directly into a premultiplied BGRA32 DIB buffer (`dst` must hold `strip.width * strip.height * 4` bytes).
pub(crate) fn render_strip_into(
    dst: &mut [u8],
    full_width: u32,
    full_height: u32,
    strip: BorderStripLayout,
    style: BorderStyle,
    dpi_scale: f32,
    maximized: bool,
) {
    let expected = (strip.width as usize)
        .saturating_mul(strip.height as usize)
        .saturating_mul(4);
    if dst.len() < expected || full_width < 2 || full_height < 2 {
        let fill_len = dst.len().min(expected);
        dst[..fill_len].fill(0);
        return;
    }
    let params = BorderParams::new(full_width, full_height, style, dpi_scale, maximized);
    let ox = strip.offset_x.max(0) as u32;
    let oy = strip.offset_y.max(0) as u32;
    let stride = (strip.width as usize) * 4;

    for ly in 0..strip.height {
        let row_start = (ly as usize) * stride;
        let gy = oy + ly;
        for lx in 0..strip.width {
            let gx = ox + lx;
            let px = params.shade_pixel(gx, gy);
            let idx = row_start + (lx as usize) * 4;
            dst[idx..idx + 4].copy_from_slice(&px);
        }
    }
}

/// Rasterizes a full anti-aliased premultiplied BGRA32 hollow rounded-rectangle border buffer.
#[cfg(test)]
pub(crate) fn render_border_bgra(
    width: u32,
    height: u32,
    style: BorderStyle,
    dpi_scale: f32,
    maximized: bool,
) -> Vec<u8> {
    let pixel_count = (width as usize).saturating_mul(height as usize);
    let mut buffer = vec![0_u8; pixel_count.saturating_mul(4)];
    if width < 2 || height < 2 {
        return buffer;
    }
    let params = BorderParams::new(width, height, style, dpi_scale, maximized);
    let band = (params.outer_r.max(params.thickness) + 2.0).ceil() as u32;
    let band_x = band.min(width);
    let band_y = band.min(height);

    for y in 0..height {
        let full_row = y < band_y || y >= height.saturating_sub(band_y);
        let row_offset = (y as usize) * (width as usize) * 4;
        if full_row {
            for x in 0..width {
                let px = params.shade_pixel(x, y);
                let idx = row_offset + (x as usize) * 4;
                buffer[idx..idx + 4].copy_from_slice(&px);
            }
        } else {
            for x in 0..band_x {
                let px = params.shade_pixel(x, y);
                let idx = row_offset + (x as usize) * 4;
                buffer[idx..idx + 4].copy_from_slice(&px);
            }
            let right_start = width.saturating_sub(band_x).max(band_x);
            for x in right_start..width {
                let px = params.shade_pixel(x, y);
                let idx = row_offset + (x as usize) * 4;
                buffer[idx..idx + 4].copy_from_slice(&px);
            }
        }
    }
    buffer
}

#[inline]
fn rounded_rect_sdf(px: f32, py: f32, half_w: f32, half_h: f32, radius: f32) -> f32 {
    let r = radius.min(half_w).min(half_h).max(0.0);
    let qx = px.abs() - (half_w - r);
    let qy = py.abs() - (half_h - r);
    let inner = qx.max(qy).min(0.0);
    // Avoid `sqrt()` along straight edges where at most one outside axis is positive.
    let outer = if qx > 0.0 && qy > 0.0 {
        (qx * qx + qy * qy).sqrt()
    } else {
        qx.max(qy).max(0.0)
    };
    outer + inner - r
}

#[cfg(test)]
#[path = "../../../../tests/win_platform/pin_window/border_pixels_tests.rs"]
mod tests;
