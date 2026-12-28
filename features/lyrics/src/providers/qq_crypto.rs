use std::io::Read as _;
use std::sync::OnceLock;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use flate2::read::ZlibDecoder;

use crate::{LyricsError, parser};

use super::qq_des::{MODE_DECRYPT, QQ_KEY, triple_des_crypt, triple_des_key_setup};

fn cached_decrypt_schedule() -> &'static [[[u8; 6]; 16]; 3] {
    static SCHED: OnceLock<[[[u8; 6]; 16]; 3]> = OnceLock::new();
    SCHED.get_or_init(|| {
        let mut schedule = [[[0u8; 6]; 16]; 3];
        triple_des_key_setup(QQ_KEY, &mut schedule, MODE_DECRYPT);
        schedule
    })
}

pub(crate) fn is_hex_string(s: &str) -> bool {
    !s.is_empty() && s.len().is_multiple_of(2) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

const MAX_QRC_HEX_BYTES: usize = 2 * 1024 * 1024;
const MAX_QRC_INFLATED_BYTES: usize = 2 * 1024 * 1024;

/// Decrypts QQ Music QRC hex payload using cached 3DES schedule (in-place) followed by zlib inflation.
pub(crate) fn decrypt_qrc_hex(hex: &str) -> Result<String, LyricsError> {
    if hex.len() > MAX_QRC_HEX_BYTES {
        return Err(LyricsError::ProviderFailed(
            "QRC encrypted payload exceeds size limit".to_owned(),
        ));
    }
    let mut buf = decode_hex(hex)?;
    if buf.is_empty() || !buf.len().is_multiple_of(8) {
        return Err(LyricsError::ProviderFailed(
            "invalid QRC encrypted length".to_owned(),
        ));
    }

    let schedule = cached_decrypt_schedule();
    let mut tmp = [0u8; 8];
    for block in buf.as_chunks_mut::<8>().0 {
        triple_des_crypt(block, &mut tmp, schedule);
        *block = tmp;
    }

    let mut decoder = ZlibDecoder::new(buf.as_slice()).take((MAX_QRC_INFLATED_BYTES + 1) as u64);
    let mut inflated = Vec::new();
    decoder
        .read_to_end(&mut inflated)
        .map_err(|err| LyricsError::ProviderFailed(err.to_string()))?;
    if inflated.len() > MAX_QRC_INFLATED_BYTES {
        return Err(LyricsError::ProviderFailed(
            "QRC decompressed payload exceeds size limit".to_owned(),
        ));
    }
    String::from_utf8(inflated).map_err(|err| LyricsError::ProviderFailed(err.to_string()))
}

/// Decrypts a QRC hex payload (or decodes plain text), extracts `LyricContent`, and converts to LRC.
pub(crate) fn decode_qrc_stream(raw: String) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let decoded = if is_hex_string(trimmed) {
        decrypt_qrc_hex(trimmed).ok()?
    } else {
        parser::decode_html_entities(trimmed).into_owned()
    };
    let content = extract_qrc_lyric_content(&decoded);
    let lrc = parser::convert_qq_verbatim_to_lrc(&content);
    if lrc.trim().is_empty() {
        None
    } else {
        Some(lrc)
    }
}

/// Extracts inner text of `<tag ...>...</tag>` (case-sensitive), unwrapping `<![CDATA[...]]>`.
pub(crate) fn extract_xml_tag_text(xml: &str, tag: &str) -> Option<String> {
    let prefix = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut search_from = 0;

    while let Some(rel) = xml[search_from..].find(&prefix) {
        let tag_start = search_from + rel;
        let after_name = tag_start + prefix.len();
        let &next_byte = xml.as_bytes().get(after_name)?;
        if next_byte != b'>' && next_byte != b'/' && !next_byte.is_ascii_whitespace() {
            search_from = after_name;
            continue;
        }
        let open_end = after_name + xml[after_name..].find('>')?;
        if open_end > tag_start && xml.as_bytes().get(open_end - 1) == Some(&b'/') {
            return None;
        }
        let content_start = open_end + 1;
        let content_end = content_start + xml[content_start..].find(&close)?;
        let raw = xml[content_start..content_end].trim();
        let unwrapped = raw
            .strip_prefix("<![CDATA[")
            .and_then(|s| s.strip_suffix("]]>"))
            .unwrap_or(raw)
            .trim();
        return Some(unwrapped.to_owned());
    }
    None
}

/// Decodes a QQ Music Base64 lyric field (or plain LRC fallback) and unescapes HTML entities.
pub(crate) fn decode_base64_lyric(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let compact: String = trimmed
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    let decoded = if let Ok(bytes) = STANDARD.decode(&compact)
        && let Ok(text) = String::from_utf8(bytes)
    {
        parser::decode_html_entities(&text).into_owned()
    } else if trimmed.contains('[') {
        parser::decode_html_entities(trimmed).into_owned()
    } else {
        return None;
    };
    let clean = decoded.trim();
    if clean.is_empty() {
        None
    } else {
        Some(clean.to_owned())
    }
}

/// Extracts `LyricContent="..."` from decompressed QRC XML, falling back to raw text.
pub(crate) fn extract_qrc_lyric_content(decompressed: &str) -> String {
    if !decompressed.contains("LyricContent=") {
        return decompressed.to_owned();
    }
    if let Some(pos) = decompressed.find("LyricContent=\"") {
        let rest = &decompressed[pos + "LyricContent=\"".len()..];
        if let Some(end) = rest.find('"') {
            return parser::decode_html_entities(&rest[..end]).into_owned();
        }
    }
    if let Some(pos) = decompressed.find("LyricContent='") {
        let rest = &decompressed[pos + "LyricContent='".len()..];
        if let Some(end) = rest.find('\'') {
            return parser::decode_html_entities(&rest[..end]).into_owned();
        }
    }
    decompressed.to_owned()
}

fn decode_hex(hex: &str) -> Result<Vec<u8>, LyricsError> {
    if !is_hex_string(hex) {
        return Err(LyricsError::ProviderFailed("non-hex QRC input".to_owned()));
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&hex[i..i + 2], 16)
                .map_err(|err| LyricsError::ProviderFailed(err.to_string()))
        })
        .collect()
}

#[cfg(test)]
#[path = "../../../../tests/lyrics/providers/qq_crypto_tests.rs"]
mod tests;
