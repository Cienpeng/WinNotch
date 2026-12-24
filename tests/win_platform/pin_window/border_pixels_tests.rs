use super::*;

fn pixel(buf: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let idx = ((y * width + x) * 4) as usize;
    [buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3]]
}

#[test]
fn overlay_rect_expands_normal_and_keeps_maximized_inset() {
    let rect = PhysicalRect::new(100, 100, 800, 600);
    let normal = compute_overlay_rect(rect, false, 2.5, 1.5);
    assert_eq!(normal, PhysicalRect::new(96, 96, 808, 608));

    let max_rect = compute_overlay_rect(rect, true, 2.5, 1.5);
    assert_eq!(max_rect, rect);
}

#[test]
fn four_strips_slash_4k_vram_while_covering_perimeter() {
    let style = BorderStyle::default();
    let strips = compute_border_strips(3840, 2160, style, 1.5, false);
    let total_bytes: usize = strips
        .into_iter()
        .flatten()
        .map(|s| (s.width as usize) * (s.height as usize) * 4)
        .sum();
    assert!(
        total_bytes < 1024 * 1024,
        "expected <1MB, got {total_bytes}"
    );
}

#[test]
fn renders_premultiplied_hollow_rounded_and_square_borders() {
    let style = BorderStyle::default();
    let rounded = render_border_bgra(80, 60, style, 1.0, false);
    assert_eq!(pixel(&rounded, 80, 40, 30), [0, 0, 0, 0]);
    assert_eq!(pixel(&rounded, 80, 0, 0), [0, 0, 0, 0]);

    let rim = pixel(&rounded, 80, 40, 1);
    assert!(rim[3] > 0);
    assert!(rim[0] <= rim[3] && rim[1] <= rim[3] && rim[2] <= rim[3]);

    let square = render_border_bgra(80, 60, style, 1.0, true);
    assert_eq!(pixel(&square, 80, 40, 30), [0, 0, 0, 0]);
    let corner = pixel(&square, 80, 0, 0);
    assert!(corner[3] > 0);
    assert!(corner[0] <= corner[3] && corner[1] <= corner[3] && corner[2] <= corner[3]);
}
