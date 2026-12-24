use std::mem::offset_of;

use super::*;

fn push_ipc_str(buf: &mut Vec<u8>, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    buf.extend_from_slice(&(units.len() as u32).to_le_bytes());
    for u in units {
        buf.extend_from_slice(&u.to_le_bytes());
    }
    buf.extend_from_slice(&0_u16.to_le_bytes());
}

fn build_list2(request_flags: u32, items: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&(items.len() as u32).to_le_bytes()); // totitems
    buf.extend_from_slice(&(items.len() as u32).to_le_bytes()); // numitems
    buf.extend_from_slice(&0_u32.to_le_bytes()); // offset
    buf.extend_from_slice(&request_flags.to_le_bytes());
    buf.extend_from_slice(&SORT_RUN_COUNT_DESCENDING.to_le_bytes());

    let mut next_offset = 20 + items.len() * 8;
    for (flags, payload) in items {
        buf.extend_from_slice(&flags.to_le_bytes());
        buf.extend_from_slice(&(next_offset as u32).to_le_bytes());
        next_offset += payload.len();
    }
    for (_, payload) in items {
        buf.extend_from_slice(payload);
    }
    buf
}

#[test]
fn verifies_c_abi_packed_struct_layouts() {
    assert_eq!(size_of::<EverythingIpcQuery2>(), 28);
    assert_eq!(offset_of!(EverythingIpcQuery2, reply_hwnd), 0);
    assert_eq!(offset_of!(EverythingIpcQuery2, reply_copydata_message), 4);
    assert_eq!(offset_of!(EverythingIpcQuery2, search_flags), 8);
    assert_eq!(offset_of!(EverythingIpcQuery2, offset), 12);
    assert_eq!(offset_of!(EverythingIpcQuery2, max_results), 16);
    assert_eq!(offset_of!(EverythingIpcQuery2, request_flags), 20);
    assert_eq!(offset_of!(EverythingIpcQuery2, sort_type), 24);
    assert_eq!(size_of::<EverythingIpcList2>(), 20);
    assert_eq!(size_of::<EverythingIpcItem2>(), 8);
}

#[test]
fn encodes_query2w_header_offset_and_utf16_payload() {
    let bytes = encode_query2w(0x1234, 7, "笔记a", 60, 60);
    assert_eq!(bytes.len(), 28 + (3 + 1) * 2);
    assert_eq!(read_u32(&bytes, 0), Some(0x1234));
    assert_eq!(read_u32(&bytes, 4), Some(7));
    assert_eq!(read_u32(&bytes, 8), Some(0));
    assert_eq!(read_u32(&bytes, 12), Some(60));
    assert_eq!(read_u32(&bytes, 16), Some(60));
    assert_eq!(read_u32(&bytes, 20), Some(DEFAULT_REQUEST_FLAGS));
    assert_eq!(read_u32(&bytes, 24), Some(SORT_RUN_COUNT_DESCENDING));

    let clamped = encode_query2w(0x1234, 8, "abc", 120, 250);
    assert_eq!(read_u32(&clamped, 12), Some(120));
    assert_eq!(read_u32(&clamped, 16), Some(MAX_IPC_RESULTS));

    let expected_utf16: Vec<u16> = "笔记a\0".encode_utf16().collect();
    let actual_utf16: Vec<u16> = bytes[28..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    assert_eq!(actual_utf16, expected_utf16);
}

#[test]
fn parses_list2_with_full_path_flag_and_preserves_totitems() {
    let mut payload_file = Vec::new();
    push_ipc_str(&mut payload_file, r"D:\Docs\笔记.md");
    payload_file.extend_from_slice(&2048_u64.to_le_bytes());
    let ft = FILETIME_UNIX_EPOCH_TICKS + 1_700_000_000 * 10_000_000;
    payload_file.extend_from_slice(&ft.to_le_bytes());

    let mut payload_dir = Vec::new();
    push_ipc_str(&mut payload_dir, r"D:\MyCode\WinNotch");
    payload_dir.extend_from_slice(&u64::MAX.to_le_bytes());
    payload_dir.extend_from_slice(&u64::MAX.to_le_bytes());

    let mut buf = build_list2(
        DEFAULT_REQUEST_FLAGS,
        &[(0, payload_file), (EVERYTHING_IPC_FOLDER, payload_dir)],
    );
    // Simulate server reporting 124 total matches while returning 2 items in this page.
    buf[0..4].copy_from_slice(&124_u32.to_le_bytes());
    let parsed = parse_everything_list2_meta(&buf).expect("valid list2");
    assert_eq!(parsed.totitems, 124);
    assert_eq!(parsed.numitems, 2);
    assert_eq!(parsed.request_flags, DEFAULT_REQUEST_FLAGS);
    assert_eq!(parsed.hits.len(), 2);

    assert_eq!(parsed.hits[0].name, "笔记.md");
    assert_eq!(parsed.hits[0].path, PathBuf::from(r"D:\Docs\笔记.md"));
    assert_eq!(parsed.hits[0].dir, PathBuf::from(r"D:\Docs"));
    assert_eq!(parsed.hits[0].size, Some(2048));
    assert_eq!(parsed.hits[0].modified_unix_secs, Some(1_700_000_000));
    assert!(!parsed.hits[0].is_dir);

    assert_eq!(parsed.hits[1].name, "WinNotch");
    assert_eq!(parsed.hits[1].path, PathBuf::from(r"D:\MyCode\WinNotch"));
    assert_eq!(parsed.hits[1].dir, PathBuf::from(r"D:\MyCode"));
    assert!(parsed.hits[1].is_dir);
    assert_eq!(parsed.hits[1].size, None);
    assert_eq!(parsed.hits[1].modified_unix_secs, None);
}

#[test]
fn parses_list2_with_name_and_path_flags_and_handles_corrupt_buffers() {
    assert!(parse_everything_list2(&[]).is_empty());
    assert!(parse_everything_list2(&[0; 19]).is_empty());

    let flags = REQ_NAME | REQ_PATH | REQ_SIZE | REQ_DATE_MODIFIED;
    let mut payload_file = Vec::new();
    push_ipc_str(&mut payload_file, "notes.txt");
    push_ipc_str(&mut payload_file, r"C:\Work");
    payload_file.extend_from_slice(&512_u64.to_le_bytes());
    let ft = FILETIME_UNIX_EPOCH_TICKS + 1_700_000_100 * 10_000_000;
    payload_file.extend_from_slice(&ft.to_le_bytes());

    let buf = build_list2(flags, &[(0, payload_file)]);
    let hits = parse_everything_list2(&buf);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "notes.txt");
    assert_eq!(hits[0].dir, PathBuf::from(r"C:\Work"));
    assert_eq!(hits[0].path, PathBuf::from(r"C:\Work\notes.txt"));
    assert_eq!(hits[0].size, Some(512));
    assert_eq!(hits[0].modified_unix_secs, Some(1_700_000_100));

    // Truncated UTF-16 payload must never panic.
    assert!(parse_everything_list2(&buf[..38]).is_empty());

    // Out-of-bounds data_offset must be safely skipped.
    let mut bad_offset = buf[..28].to_vec();
    bad_offset[24..28].copy_from_slice(&9999_u32.to_le_bytes());
    assert!(parse_everything_list2(&bad_offset).is_empty());
}
