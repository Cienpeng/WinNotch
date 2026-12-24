use std::path::PathBuf;

pub(crate) const EVERYTHING_IPC_COPYDATA_QUERY2W: usize = 18;
pub(crate) const REQ_NAME: u32 = 0x0000_0001;
pub(crate) const REQ_PATH: u32 = 0x0000_0002;
pub(crate) const REQ_FULL_PATH_AND_FILE_NAME: u32 = 0x0000_0004;
pub(crate) const REQ_SIZE: u32 = 0x0000_0010;
pub(crate) const REQ_DATE_MODIFIED: u32 = 0x0000_0040;
pub(crate) const DEFAULT_REQUEST_FLAGS: u32 =
    REQ_FULL_PATH_AND_FILE_NAME | REQ_SIZE | REQ_DATE_MODIFIED;
pub(crate) const SORT_RUN_COUNT_DESCENDING: u32 = 20;
pub(crate) const EVERYTHING_IPC_FOLDER: u32 = 0x0000_0001;
pub(crate) const EVERYTHING_IPC_DRIVE: u32 = 0x0000_0002;
pub(crate) const MAX_IPC_RESULTS: u32 = 100;
const FILETIME_UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;

/// Single file or directory match returned by Everything IPC (`QUERY2W`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EverythingHit {
    pub name: String,
    pub path: PathBuf,
    pub dir: PathBuf,
    pub size: Option<u64>,
    pub modified_unix_secs: Option<i64>,
    pub is_dir: bool,
}

/// Outcome of an Everything IPC query; degrades cleanly when Everything is absent or timed out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EverythingStatus {
    Available {
        hits: Vec<EverythingHit>,
        total_count: u32,
    },
    Unavailable,
}

/// C-ABI `EVERYTHING_IPC_QUERY2` header (strictly 28 bytes; `reply_hwnd` is 32-bit even on x64).
#[repr(C, packed)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EverythingIpcQuery2 {
    pub(crate) reply_hwnd: u32,
    pub(crate) reply_copydata_message: u32,
    pub(crate) search_flags: u32,
    pub(crate) offset: u32,
    pub(crate) max_results: u32,
    pub(crate) request_flags: u32,
    pub(crate) sort_type: u32,
}

impl EverythingIpcQuery2 {
    pub(crate) fn to_le_bytes(self) -> [u8; 28] {
        let reply_hwnd = self.reply_hwnd;
        let reply_copydata_message = self.reply_copydata_message;
        let search_flags = self.search_flags;
        let offset = self.offset;
        let max_results = self.max_results;
        let request_flags = self.request_flags;
        let sort_type = self.sort_type;

        let mut out = [0_u8; 28];
        out[0..4].copy_from_slice(&reply_hwnd.to_le_bytes());
        out[4..8].copy_from_slice(&reply_copydata_message.to_le_bytes());
        out[8..12].copy_from_slice(&search_flags.to_le_bytes());
        out[12..16].copy_from_slice(&offset.to_le_bytes());
        out[16..20].copy_from_slice(&max_results.to_le_bytes());
        out[20..24].copy_from_slice(&request_flags.to_le_bytes());
        out[24..28].copy_from_slice(&sort_type.to_le_bytes());
        out
    }
}

/// C-ABI `EVERYTHING_IPC_LIST2` header (20 bytes).
#[repr(C, packed)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EverythingIpcList2 {
    pub(crate) totitems: u32,
    pub(crate) numitems: u32,
    pub(crate) offset: u32,
    pub(crate) request_flags: u32,
    pub(crate) sort_type: u32,
}

/// C-ABI `EVERYTHING_IPC_ITEM2` entry (8 bytes).
#[repr(C, packed)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EverythingIpcItem2 {
    pub(crate) flags: u32,
    pub(crate) data_offset: u32,
}

/// Parsed `EVERYTHING_IPC_LIST2` payload together with header diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedList2 {
    pub(crate) totitems: u32,
    pub(crate) numitems: u32,
    pub(crate) request_flags: u32,
    pub(crate) sort_type: u32,
    pub(crate) hits: Vec<EverythingHit>,
}

/// Encodes a packed `EVERYTHING_IPC_QUERY2` header followed by a null-terminated UTF-16LE query.
pub(crate) fn encode_query2w(
    reply_hwnd: u32,
    reply_tag: u32,
    query: &str,
    offset: u32,
    max_results: u32,
) -> Vec<u8> {
    let header = EverythingIpcQuery2 {
        reply_hwnd,
        reply_copydata_message: reply_tag,
        search_flags: 0,
        offset,
        max_results: max_results.clamp(1, MAX_IPC_RESULTS),
        request_flags: DEFAULT_REQUEST_FLAGS,
        sort_type: SORT_RUN_COUNT_DESCENDING,
    };
    let mut buf = Vec::with_capacity(size_of::<EverythingIpcQuery2>() + (query.len() + 1) * 2);
    buf.extend_from_slice(&header.to_le_bytes());
    for unit in query.encode_utf16() {
        buf.extend_from_slice(&unit.to_le_bytes());
    }
    buf.extend_from_slice(&0_u16.to_le_bytes());
    buf
}

/// Safely parses an `EVERYTHING_IPC_LIST2` reply buffer and returns header metadata + hits.
pub(crate) fn parse_everything_list2_meta(buf: &[u8]) -> Option<ParsedList2> {
    let header_len = size_of::<EverythingIpcList2>();
    if buf.len() < header_len {
        return None;
    }
    let totitems = read_u32(buf, 0)?;
    let numitems = read_u32(buf, 4)?;
    let _offset = read_u32(buf, 8)?;
    let request_flags = read_u32(buf, 12)?;
    let sort_type = read_u32(buf, 16)?;

    let item_len = size_of::<EverythingIpcItem2>();
    let max_fit = (buf.len() - header_len) / item_len;
    let count = (numitems as usize).min(max_fit);
    let mut hits = Vec::with_capacity(count);

    let mut utf16_scratch = Vec::new();
    for idx in 0..count {
        let item_off = header_len + idx * item_len;
        let (Some(flags), Some(data_offset)) =
            (read_u32(buf, item_off), read_u32(buf, item_off + 4))
        else {
            break;
        };
        let is_dir = (flags & (EVERYTHING_IPC_FOLDER | EVERYTHING_IPC_DRIVE)) != 0;
        let Some(hit) = parse_item_payload(
            buf,
            data_offset as usize,
            request_flags,
            is_dir,
            &mut utf16_scratch,
        ) else {
            continue;
        };
        hits.push(hit);
    }

    Some(ParsedList2 {
        totitems,
        numitems,
        request_flags,
        sort_type,
        hits,
    })
}

/// Safely parses an `EVERYTHING_IPC_LIST2` reply buffer with strict bounds checking.
#[allow(dead_code)]
pub(crate) fn parse_everything_list2(buf: &[u8]) -> Vec<EverythingHit> {
    parse_everything_list2_meta(buf)
        .map(|parsed| parsed.hits)
        .unwrap_or_default()
}

fn parse_item_payload(
    buf: &[u8],
    start: usize,
    request_flags: u32,
    is_dir: bool,
    utf16_scratch: &mut Vec<u16>,
) -> Option<EverythingHit> {
    let mut cursor = start;
    if cursor > buf.len() {
        return None;
    }
    let mut name = String::new();
    let mut dir = String::new();
    let mut full_path = String::new();
    let mut size: Option<u64> = None;
    let mut modified_unix_secs: Option<i64> = None;

    // Parse fields strictly in ascending EVERYTHING_IPC_QUERY2_REQUEST_* bit order.
    for bit_shift in 0..16 {
        let bit = 1_u32 << bit_shift;
        if (request_flags & bit) == 0 {
            continue;
        }
        match bit {
            REQ_NAME => name = read_ipc_string_w(buf, &mut cursor, utf16_scratch)?,
            REQ_PATH => dir = read_ipc_string_w(buf, &mut cursor, utf16_scratch)?,
            REQ_FULL_PATH_AND_FILE_NAME => {
                full_path = read_ipc_string_w(buf, &mut cursor, utf16_scratch)?
            }
            // EXTENSION, FILE_LIST_FILE_NAME, HIGHLIGHTED_* string fields
            0x0008 | 0x0200 | 0x2000 | 0x4000 | 0x8000 => {
                skip_ipc_string_w(buf, &mut cursor)?;
            }
            REQ_SIZE => {
                let raw = read_u64(buf, cursor)?;
                cursor = cursor.checked_add(8)?;
                if !is_dir && raw != u64::MAX {
                    size = Some(raw);
                }
            }
            REQ_DATE_MODIFIED => {
                let ft = read_u64(buf, cursor)?;
                cursor = cursor.checked_add(8)?;
                modified_unix_secs = filetime_to_unix_secs(ft);
            }
            // DATE_CREATED, DATE_ACCESSED, DATE_RUN, DATE_RECENTLY_CHANGED (8-byte FILETIME)
            0x0020 | 0x0080 | 0x0800 | 0x1000 => {
                cursor = cursor.checked_add(8)?;
                if cursor > buf.len() {
                    return None;
                }
            }
            // ATTRIBUTES, RUN_COUNT (4-byte DWORD)
            0x0100 | 0x0400 => {
                cursor = cursor.checked_add(4)?;
                if cursor > buf.len() {
                    return None;
                }
            }
            _ => {}
        }
    }

    if !full_path.is_empty() {
        let path = PathBuf::from(full_path);
        let derived_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let derived_dir = path.parent().map(PathBuf::from).unwrap_or_default();
        return Some(EverythingHit {
            name: derived_name,
            path,
            dir: derived_dir,
            size,
            modified_unix_secs,
            is_dir,
        });
    }

    if name.is_empty() && dir.is_empty() {
        return None;
    }
    let dir_path = PathBuf::from(dir);
    let path = if dir_path.as_os_str().is_empty() {
        PathBuf::from(&name)
    } else if name.is_empty() {
        dir_path.clone()
    } else {
        dir_path.join(&name)
    };
    Some(EverythingHit {
        name,
        path,
        dir: dir_path,
        size,
        modified_unix_secs,
        is_dir,
    })
}

fn skip_ipc_string_w(buf: &[u8], cursor: &mut usize) -> Option<()> {
    let char_len = read_u32(buf, *cursor)? as usize;
    let str_start = cursor.checked_add(4)?;
    let total_units = char_len.checked_add(1)?;
    let byte_len = total_units.checked_mul(2)?;
    let str_end = str_start.checked_add(byte_len)?;
    if str_end > buf.len() {
        return None;
    }
    *cursor = str_end;
    Some(())
}

fn read_ipc_string_w(buf: &[u8], cursor: &mut usize, scratch: &mut Vec<u16>) -> Option<String> {
    let char_len = read_u32(buf, *cursor)? as usize;
    let str_start = cursor.checked_add(4)?;
    let total_units = char_len.checked_add(1)?;
    let byte_len = total_units.checked_mul(2)?;
    let str_end = str_start.checked_add(byte_len)?;
    if str_end > buf.len() {
        return None;
    }
    scratch.clear();
    scratch.reserve(char_len);
    for i in 0..char_len {
        let off = str_start + i * 2;
        scratch.push(u16::from_le_bytes([buf[off], buf[off + 1]]));
    }
    *cursor = str_end;
    Some(String::from_utf16_lossy(scratch))
}

fn read_u32(buf: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let slice = buf.get(offset..end)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u64(buf: &[u8], offset: usize) -> Option<u64> {
    let end = offset.checked_add(8)?;
    let slice = buf.get(offset..end)?;
    Some(u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

fn filetime_to_unix_secs(filetime: u64) -> Option<i64> {
    if filetime == u64::MAX || filetime < FILETIME_UNIX_EPOCH_TICKS {
        return None;
    }
    Some(((filetime - FILETIME_UNIX_EPOCH_TICKS) / 10_000_000) as i64)
}

#[cfg(test)]
#[path = "../../../tests/win_platform/everything_proto_tests.rs"]
mod tests;
