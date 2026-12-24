use super::*;

#[test]
fn decode_wide_path_handles_unicode_and_invalid_lengths() {
    let mut raw: Vec<u16> = r"C:\测试\demo.txt".encode_utf16().collect();
    let len = raw.len();
    raw.push(0);

    let decoded = decode_wide_path(&raw, len).expect("valid path decodes");
    assert_eq!(decoded, PathBuf::from(r"C:\测试\demo.txt"));
    assert!(decode_wide_path(&raw, 0).is_none());
    assert!(decode_wide_path(&raw, raw.len() + 1).is_none());
    assert!(decode_wide_path(&[0, 0], 1).is_none());
}
