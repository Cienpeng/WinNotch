use super::*;

#[test]
fn build_cf_hdrop_bytes_encodes_header_unicode_paths_and_double_null() {
    let paths = vec![
        PathBuf::from(r"\\?\C:\Temp\文件.txt"),
        PathBuf::from(r"C:\Temp\b.png"),
    ];
    let bytes = build_cf_hdrop_bytes(&paths);
    assert!(bytes.len() > DROPFILES_HEADER_SIZE);

    let p_files = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let f_wide = i32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    assert_eq!(p_files, 20);
    assert_eq!(f_wide, 1);

    let utf16: Vec<u16> = bytes[DROPFILES_HEADER_SIZE..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    assert_eq!(&utf16[utf16.len() - 2..], &[0, 0]);

    let decoded: Vec<String> = utf16[..utf16.len() - 1]
        .split(|&u| u == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf16(s).expect("valid utf16"))
        .collect();
    assert_eq!(decoded, vec![r"C:\Temp\文件.txt", r"C:\Temp\b.png"]);
}
