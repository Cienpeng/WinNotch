use super::*;

#[test]
fn input_line_height_stays_compact_across_dpi_scales() {
    for scale in [0.9_f32, 1.0, 1.25, 1.5, 2.0] {
        let font_size = INPUT_FONT_SIZE * scale;
        let lh = input_line_height(font_size);
        let ratio = lh / font_size;
        assert!((1.2..=1.25).contains(&ratio));
        assert!(lh < LAUNCHER_CAPSULE_HEIGHT * scale);
    }
}
