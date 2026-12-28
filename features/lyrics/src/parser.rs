use std::borrow::Cow;

use crate::{LyricLine, SyncedLyrics};

const MERGE_TOLERANCE_MS: u64 = 350;

/// Parses standard LRC text into sorted `(start_ms, clean_text)` entries.
pub fn parse_lrc_entries(raw: &str) -> Vec<(u64, String)> {
    let mut offset_ms: i64 = 0;
    let mut entries = Vec::new();

    for raw_line in raw.lines() {
        let line = decode_html_entities(raw_line).trim().to_owned();
        if line.is_empty() {
            continue;
        }
        if let Some(off) = parse_offset_tag(&line) {
            offset_ms = off;
            continue;
        }

        let (timestamps, remainder) = extract_leading_timestamps(&line);
        if timestamps.is_empty() {
            continue;
        }
        let cleaned = clean_lyric_text(remainder);
        if cleaned.is_empty() || is_junk_credit_line(&cleaned) {
            continue;
        }
        for ts in timestamps {
            let shifted = (ts as i64).saturating_add(offset_ms).max(0) as u64;
            entries.push((shifted, cleaned.clone()));
        }
    }

    entries.sort_by_key(|(ms, _)| *ms);
    entries
}

/// Converts QQ Music verbatim `[start_ms,dur_ms]word(ms,dur)` lyrics into standard LRC lines.
pub fn convert_qq_verbatim_to_lrc(raw: &str) -> String {
    let mut out = String::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((start_ms, rest)) = parse_qq_line_prefix(trimmed) {
            let plain = strip_qq_word_timings(rest);
            let clean = clean_lyric_text(&plain);
            if !clean.is_empty() {
                out.push_str(&format_lrc_timestamp(start_ms));
                out.push_str(&clean);
                out.push('\n');
            }
        } else {
            out.push_str(trimmed);
            out.push('\n');
        }
    }
    out
}

/// Parses original and optional translation LRC streams and aligns lines within `±350ms` in `O(N+M)`.
pub fn merge_bilingual(original_lrc: &str, translation_lrc: Option<&str>) -> SyncedLyrics {
    let orig_entries = parse_lrc_entries(original_lrc);
    let trans_entries = translation_lrc.map(parse_lrc_entries).unwrap_or_default();

    let mut lines = Vec::with_capacity(orig_entries.len());
    let mut t_cursor = 0usize;

    for (start_ms, original) in orig_entries {
        while t_cursor < trans_entries.len()
            && trans_entries[t_cursor].0 + MERGE_TOLERANCE_MS < start_ms
        {
            t_cursor += 1;
        }
        let mut best: Option<(usize, u64)> = None;
        let mut probe = t_cursor;
        while probe < trans_entries.len() {
            let (t_ms, ref t_text) = trans_entries[probe];
            if t_ms > start_ms.saturating_add(MERGE_TOLERANCE_MS) {
                break;
            }
            if !t_text.is_empty() {
                let diff = start_ms.abs_diff(t_ms);
                if diff <= MERGE_TOLERANCE_MS && best.is_none_or(|(_, best_diff)| diff < best_diff)
                {
                    best = Some((probe, diff));
                }
            }
            probe += 1;
        }
        let mut line = LyricLine::new(start_ms, original);
        if let Some((idx, _)) = best {
            line = line.with_translation(trans_entries[idx].1.clone());
            t_cursor = idx + 1;
        }
        lines.push(line);
    }

    SyncedLyrics::new(lines)
}

/// Decodes common XML/HTML named and numeric entities, borrowing input when no `&` is present.
pub fn decode_html_entities(input: &str) -> Cow<'_, str> {
    if !input.contains('&') {
        return Cow::Borrowed(input);
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        if let Some(semi) = tail[1..].find(';').filter(|&i| i > 0 && i <= 10)
            && let Some(ch) = decode_single_entity(&tail[1..=semi])
        {
            out.push(ch);
            rest = &tail[semi + 2..];
            continue;
        }
        out.push('&');
        rest = &tail[1..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

fn decode_single_entity(name: &str) -> Option<char> {
    match name {
        "apos" => Some('\''),
        "quot" => Some('"'),
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "nbsp" => Some(' '),
        _ => {
            let num = name.strip_prefix('#')?;
            let code = match num.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => num.parse::<u32>().ok()?,
            };
            char::from_u32(code)
        }
    }
}

fn parse_offset_tag(line: &str) -> Option<i64> {
    let inner = line.strip_prefix("[offset:")?.strip_suffix(']')?;
    inner.trim().parse::<i64>().ok()
}

fn extract_leading_timestamps(mut s: &str) -> (Vec<u64>, &str) {
    let mut timestamps = Vec::new();
    while s.starts_with('[') {
        let Some(end) = s.find(']') else {
            break;
        };
        let tag = &s[1..end];
        if let Some(ms) = parse_timestamp_ms(tag) {
            timestamps.push(ms);
            s = &s[end + 1..];
        } else {
            break;
        }
    }
    (timestamps, s)
}

fn parse_timestamp_ms(tag: &str) -> Option<u64> {
    let (min_str, rest) = tag.split_once(':')?;
    if min_str.is_empty() || !min_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mins: u64 = min_str.parse().ok()?;
    let (sec_str, frac_str) = match rest.split_once(['.', ':']) {
        Some((s, f)) => (s, Some(f)),
        None => (rest, None),
    };
    if sec_str.is_empty() || !sec_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let secs: u64 = sec_str.parse().ok()?;
    let millis = match frac_str {
        None => 0,
        Some(f) if !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()) => match f.len() {
            1 => f.parse::<u64>().ok()? * 100,
            2 => f.parse::<u64>().ok()? * 10,
            _ => f[..3].parse::<u64>().ok()?,
        },
        Some(_) => return None,
    };
    Some(
        mins.saturating_mul(60_000)
            .saturating_add(secs.saturating_mul(1_000))
            .saturating_add(millis),
    )
}

fn parse_qq_line_prefix(line: &str) -> Option<(u64, &str)> {
    let after_open = line.strip_prefix('[')?;
    let close = after_open.find(']')?;
    let (start_str, dur_str) = after_open[..close].split_once(',')?;
    let valid = !dur_str.is_empty()
        && start_str.bytes().all(|b| b.is_ascii_digit())
        && dur_str.bytes().all(|b| b.is_ascii_digit());
    if !valid {
        return None;
    }
    Some((start_str.parse::<u64>().ok()?, &after_open[close + 1..]))
}

fn strip_qq_word_timings(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open) = rest.find('(') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find(')') {
            let inside = &after_open[..close];
            if let Some((a, b)) = inside.split_once(',')
                && !a.is_empty()
                && !b.is_empty()
                && a.bytes().all(|c| c.is_ascii_digit())
                && b.bytes().all(|c| c.is_ascii_digit())
            {
                rest = &after_open[close + 1..];
                continue;
            }
        }
        out.push('(');
        rest = after_open;
    }
    out.push_str(rest);
    out
}

fn format_lrc_timestamp(ms: u64) -> String {
    let mins = ms / 60_000;
    let secs = (ms % 60_000) / 1_000;
    let millis = ms % 1_000;
    format!("[{mins:02}:{secs:02}.{millis:03}]")
}

fn clean_lyric_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn is_junk_credit_line(text: &str) -> bool {
    let trimmed = text.trim();
    if matches!(
        trimmed,
        "//" | "~" | "-" | "纯音乐，请欣赏" | "纯音乐,请欣赏"
    ) {
        return true;
    }
    const COLON_KEYS: &str = "作词|作曲|编曲|词曲|词/曲|作词/作曲|制作人|制作|混音|和声|合声|\
        母带|演唱|原唱|录音|监制|出品|发行|翻译|吉他|贝斯|鼓|钢琴|弦乐|词|曲|lyrics by|\
        lyricist|composed by|composer|arranged by|arranger|produced by|producer|written by|\
        mixed by|mastered by|music by|words by|op|sp|lrc";
    const SPACE_PREFIXES: &str = "lyrics by |composed by |arranged by |produced by |\
        written by |mixed by |mastered by |作词 |作曲 |编曲 |制作人 ";

    if let Some((key, _)) = trimmed.split_once([':', '：']) {
        let key_lower = key.trim().to_lowercase();
        if !key_lower.is_empty() && COLON_KEYS.split('|').any(|k| k == key_lower) {
            return true;
        }
    }
    let lower = trimmed.to_lowercase();
    SPACE_PREFIXES
        .split('|')
        .any(|prefix| lower.starts_with(prefix))
}

#[cfg(test)]
#[path = "../../../tests/lyrics/parser_tests.rs"]
mod tests;
