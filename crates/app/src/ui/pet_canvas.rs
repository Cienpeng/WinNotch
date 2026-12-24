use gpui_kit::{
    Bounds, IntoElement, Styled as _, canvas, fill, point, px, rgba, size as gpui_size,
};
use pet::{PetPose, PetSkin, get_skin};

/// Renders a crisp, integer-snapped pixel-art pet frame at logical `target_size` (`width == height`).
///
/// Adjacent same-color pixels on each row are run-length merged into single quads and snapped to
/// shared physical-pixel edges, staying razor-sharp at 100% / 125% / 150% DPI and any `ui_scale`.
pub(crate) fn render_pet_canvas(
    skin_id: &str,
    pose: PetPose,
    frame: usize,
    target_size: f32,
) -> impl IntoElement {
    let skin = get_skin(skin_id);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            paint_pet_skin(
                skin,
                pose,
                frame,
                bounds,
                window.scale_factor(),
                |quad_bounds, color| {
                    window.paint_quad(fill(quad_bounds, rgba((color << 8) | 0xFF)));
                },
            );
        },
    )
    .w(px(target_size))
    .h(px(target_size))
    .flex_shrink_0()
}

fn paint_pet_skin(
    skin: &'static PetSkin,
    pose: PetPose,
    frame: usize,
    bounds: Bounds<gpui_kit::Pixels>,
    scale_factor: f32,
    mut draw_rect: impl FnMut(Bounds<gpui_kit::Pixels>, u32),
) {
    let gw = skin.width();
    let gh = skin.height();
    if gw == 0 || gh == 0 {
        return;
    }

    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let bw = bounds.size.width.as_f32();
    let bh = bounds.size.height.as_f32();
    if bw <= 0.0 || bh <= 0.0 {
        return;
    }

    // Fit square-pixel grid inside `bounds` while keeping it centered and integer-aligned.
    let side_phys = (bw.min(bh) * scale).round().max(gw.max(gh) as f32);
    let phys_w = side_phys;
    let phys_h = side_phys * (gh as f32 / gw as f32);
    let origin_x_phys = (bounds.origin.x.as_f32() * scale + (bw * scale - phys_w) * 0.5).round();
    let origin_y_phys = (bounds.origin.y.as_f32() * scale + (bh * scale - phys_h) * 0.5).round();

    let x_edge = |x: u16| -> f32 { origin_x_phys + ((x as f32 * phys_w) / gw as f32).round() };
    let y_edge = |y: u16| -> f32 { origin_y_phys + ((y as f32 * phys_h) / gh as f32).round() };

    for y in 0..gh {
        let Some(row) = skin.row_at(pose, frame, y) else {
            continue;
        };
        let bytes = row.as_bytes();
        let py0 = y_edge(y);
        let py1 = y_edge(y + 1);
        if py1 <= py0 {
            continue;
        }

        let mut x: u16 = 0;
        while x < gw {
            let Some(color) = bytes.get(x as usize).and_then(|b| skin.color_for_byte(*b)) else {
                x += 1;
                continue;
            };
            let run_start = x;
            x += 1;
            while x < gw
                && bytes.get(x as usize).and_then(|b| skin.color_for_byte(*b)) == Some(color)
            {
                x += 1;
            }
            let px0 = x_edge(run_start);
            let px1 = x_edge(x);
            if px1 > px0 {
                let rect = Bounds::new(
                    point(px(px0 / scale), px(py0 / scale)),
                    gpui_size(px((px1 - px0) / scale), px((py1 - py0) / scale)),
                );
                draw_rect(rect, color);
            }
        }
    }
}
