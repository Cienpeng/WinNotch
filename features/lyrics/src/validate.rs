use crate::providers::scoring::{normalize_clean, split_artist_tokens};
use crate::{LyricLine, SyncedLyrics, TrackQuery, parser};

/// Minimum number of real lyric lines required after stripping metadata headers.
pub const MIN_VALID_LYRIC_LINES: usize = 5;

/// Maximum permitted duration delta (`±5s`) between SMTC metadata and resolved lyrics.
pub const MAX_DURATION_DIFF_MS: u64 = 5_000;

const MIN_COVERAGE_TRACK_DURATION_MS: u64 = 60_000;
const MIN_COVERAGE_PERCENT: u64 = 35;
const HEADER_SOLO_TITLE_MAX_MS: u64 = 2_000;

/// Reason a lyric payload was rejected before returning to UI or writing SQLite cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LyricRejectReason {
    TooFewLines {
        count: usize,
        min: usize,
    },
    DurationMismatch {
        expected_ms: u64,
        actual_ms: u64,
    },
    TruncatedTimeline {
        last_line_ms: u64,
        expected_ms: u64,
        min_required_ms: u64,
    },
}

/// Strips credit lines anywhere and leading `"Title - Artist"` / pure-title header lines.
pub fn strip_header_metadata_lines(lines: &mut Vec<LyricLine>, query: &TrackQuery) {
    lines.retain(|line| !parser::is_junk_credit_line(&line.original));
    for _ in 0..2 {
        let remove_first = lines
            .first()
            .is_some_and(|line| is_header_title_artist_line(line, query));
        if !remove_first {
            break;
        }
        lines.remove(0);
    }
}

fn is_header_title_artist_line(line: &LyricLine, query: &TrackQuery) -> bool {
    let q_title = normalize_clean(&query.title);
    if q_title.is_empty() {
        return false;
    }
    let raw = line.original.trim();
    if raw.is_empty() {
        return true;
    }

    let q_artists = split_artist_tokens(&query.artist);
    for sep in [" - ", " — ", " – ", " / "] {
        if let Some((left, right)) = raw.split_once(sep) {
            let l_clean = normalize_clean(left);
            let r_clean = normalize_clean(right);
            if l_clean.is_empty() || r_clean.is_empty() {
                continue;
            }
            let forward = l_clean == q_title
                && (q_artists.is_empty()
                    || q_artists
                        .iter()
                        .any(|qa| r_clean.contains(qa) || qa.contains(&r_clean)));
            let reverse = r_clean == q_title
                && (q_artists.is_empty()
                    || q_artists
                        .iter()
                        .any(|qa| l_clean.contains(qa) || qa.contains(&l_clean)));
            if forward || reverse {
                return true;
            }
        }
    }

    line.start_ms <= HEADER_SOLO_TITLE_MAX_MS && normalize_clean(raw) == q_title
}

/// Strips metadata/header rows and verifies line count, duration match, and timeline coverage.
pub fn sanitize_and_validate(
    query: &TrackQuery,
    lyrics: &mut SyncedLyrics,
) -> Result<(), LyricRejectReason> {
    strip_header_metadata_lines(&mut lyrics.lines, query);
    let count = lyrics.lines.len();
    if count < MIN_VALID_LYRIC_LINES {
        return Err(LyricRejectReason::TooFewLines {
            count,
            min: MIN_VALID_LYRIC_LINES,
        });
    }

    if let Some(expected_ms) = query.duration_ms.filter(|&d| d > 0) {
        if let Some(actual_ms) = lyrics.track_duration_ms.filter(|&d| d > 0) {
            if expected_ms.abs_diff(actual_ms) > MAX_DURATION_DIFF_MS {
                return Err(LyricRejectReason::DurationMismatch {
                    expected_ms,
                    actual_ms,
                });
            }
        } else if expected_ms > MIN_COVERAGE_TRACK_DURATION_MS {
            let min_required_ms = expected_ms.saturating_mul(MIN_COVERAGE_PERCENT) / 100;
            let last_line_ms = lyrics.lines.last().map_or(0, |l| l.start_ms);
            if last_line_ms < min_required_ms {
                return Err(LyricRejectReason::TruncatedTimeline {
                    last_line_ms,
                    expected_ms,
                    min_required_ms,
                });
            }
        }
    }

    Ok(())
}

/// Returns `true` when title & artist contain no CJK/Hangul/Kana scripts and >= 85% Latin letters.
pub fn is_latin_dominant_query(query: &TrackQuery) -> bool {
    let mut alpha_total = 0usize;
    let mut latin_total = 0usize;

    let artist = query.artist.trim();
    let texts = [
        query.title.trim(),
        if artist == "未知艺术家" {
            ""
        } else {
            artist
        },
    ];

    for text in texts {
        for ch in text.chars() {
            if is_cjk_korean_japanese(ch) {
                return false;
            }
            if ch.is_alphabetic() {
                alpha_total += 1;
                if ch.is_ascii_alphabetic()
                    || matches!(ch, '\u{00C0}'..='\u{024F}' | '\u{1E00}'..='\u{1EFF}')
                {
                    latin_total += 1;
                }
            }
        }
    }

    alpha_total > 0 && latin_total * 100 >= alpha_total * 85
}

fn is_cjk_korean_japanese(ch: char) -> bool {
    matches!(
        ch,
        '\u{3040}'..='\u{30FF}'
            | '\u{31F0}'..='\u{31FF}'
            | '\u{AC00}'..='\u{D7AF}'
            | '\u{1100}'..='\u{11FF}'
            | '\u{3130}'..='\u{318F}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{3400}'..='\u{4DBF}'
    )
}

/// Returns `true` when the original lyric text is predominantly non-Chinese (English, Japanese,
/// Korean, etc.) so untranslated hits can probe another domestic bilingual provider.
pub fn is_likely_non_chinese_lyrics(lyrics: &SyncedLyrics) -> bool {
    let mut han_count = 0usize;
    let mut kana_count = 0usize;
    let mut hangul_count = 0usize;
    let mut alpha_count = 0usize;

    for line in &lyrics.lines {
        for ch in line.original.chars() {
            if !ch.is_alphabetic() {
                continue;
            }
            alpha_count += 1;
            match ch {
                '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' => han_count += 1,
                '\u{3040}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}' => kana_count += 1,
                '\u{AC00}'..='\u{D7AF}' | '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' => {
                    hangul_count += 1
                }
                _ => {}
            }
        }
    }

    if alpha_count == 0 {
        return false;
    }
    if kana_count >= 5 || kana_count.saturating_mul(100) >= alpha_count.saturating_mul(10) {
        return true;
    }
    if hangul_count >= 5 || hangul_count.saturating_mul(100) >= alpha_count.saturating_mul(10) {
        return true;
    }
    han_count.saturating_mul(100) < alpha_count.saturating_mul(30)
}

#[cfg(test)]
#[path = "../../../tests/lyrics/validate_tests.rs"]
mod tests;
