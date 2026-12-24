use super::*;

#[test]
fn rgb_to_colorref_packs_bgr_bytes() {
    assert_eq!(rgb_to_colorref(0xD6, 0xDC, 0xE5), 0x00E5_DCD6);
    assert_eq!(SETTINGS_BORDER_COLORREF, 0x00E5_DCD6);
}
