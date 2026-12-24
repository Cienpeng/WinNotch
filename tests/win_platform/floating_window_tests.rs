use super::*;

#[test]
fn opacity_clamps_and_maps_to_alpha_byte() {
    assert_eq!(clamp_sticker_opacity(0.0), 0.2);
    assert_eq!(clamp_sticker_opacity(-1.0), 0.2);
    assert_eq!(clamp_sticker_opacity(1.5), 1.0);
    assert_eq!(clamp_sticker_opacity(f32::NAN), 1.0);
    assert_eq!(opacity_to_alpha(0.2), 51);
    assert_eq!(opacity_to_alpha(1.0), 255);
    assert_eq!(opacity_to_alpha(0.5), 128);
}
