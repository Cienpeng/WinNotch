use super::*;

#[test]
fn bgra_to_rgba_unpremultiplies_and_applies_mask_when_alpha_is_zero() {
    // Premultiplied semi-transparent red (R=128, G=0, B=0, A=128) -> (255, 0, 0, 128)
    let premul = [0_u8, 0, 128, 128];
    let out = bgra_to_rgba(&premul, None, true);
    assert_eq!(out, vec![255, 0, 0, 128]);

    // Zero-alpha 2-pixel icon with black (opaque) + white (transparent) mask
    let zero_alpha = [0_u8, 0, 255, 0, 255, 0, 0, 0];
    let mask = [0_u8, 0, 0, 0, 255, 255, 255, 0];
    let masked = bgra_to_rgba(&zero_alpha, Some(&mask), false);
    assert_eq!(masked, vec![255, 0, 0, 255, 0, 0, 255, 0]);
}
