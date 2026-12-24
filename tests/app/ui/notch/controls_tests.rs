use super::*;

#[test]
fn format_mmss_renders_zero_padded_seconds() {
    assert_eq!(format_mmss(0), "0:00");
    assert_eq!(format_mmss(65), "1:05");
    assert_eq!(format_mmss(253), "4:13");
}
