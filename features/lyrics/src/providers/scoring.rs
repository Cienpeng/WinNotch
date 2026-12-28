use crate::TrackQuery;

const MAJOR_VARIANT_WORDS: &str = "live remix cover dj instrumental inst acoustic demo vevo karaoke unplugged nightcore concert mashup medley acapella reprise slowed";
const MAJOR_VARIANT_PHRASES: &[&str] = &["off vocal", "sped up", "live from", "live at"];
const MAJOR_VARIANT_CJK: &str =
    "伴奏 翻唱 现场 纯音乐 消音 串烧 dj版 live版 remix版 加速版 降调版 电音版";
const MINOR_EDITION_TAGS: &[&str] = &["explicit", "clean", "radio edit"];

/// Builds ordered search keywords from raw and cleaned title/artist metadata.
pub(crate) fn build_search_keywords(query: &TrackQuery) -> Vec<String> {
    let raw_title = query.title.trim();
    let raw_artist = query.artist.trim();
    let clean_title = strip_title_suffixes(raw_title);
    let clean_artist = strip_title_suffixes(raw_artist);

    let mut keywords = Vec::new();
    let mut push_unique = |kw: String| {
        let trimmed = kw.trim();
        if !trimmed.is_empty() && !keywords.iter().any(|existing| existing == trimmed) {
            keywords.push(trimmed.to_owned());
        }
    };

    if !raw_artist.is_empty() && raw_artist != "未知艺术家" {
        push_unique(format!("{raw_title} {raw_artist}"));
        if !clean_title.is_empty() && !clean_artist.is_empty() {
            push_unique(format!("{clean_title} {clean_artist}"));
        }
    }
    push_unique(raw_title.to_owned());
    if !clean_title.is_empty() {
        push_unique(clean_title);
    }
    keywords
}

pub(crate) fn normalize_full(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;
    for ch in input.chars().flat_map(char::to_lowercase) {
        if ch.is_alphanumeric() {
            out.push(ch);
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_owned()
}

pub(crate) fn strip_title_suffixes(input: &str) -> String {
    let mut no_brackets = String::with_capacity(input.len());
    let mut depth: usize = 0;
    for ch in input.chars() {
        match ch {
            '(' | '（' | '[' | '【' => depth = depth.saturating_add(1),
            ')' | '）' | ']' | '】' => depth = depth.saturating_sub(1),
            _ if depth == 0 => no_brackets.push(ch),
            _ => {}
        }
    }
    let mut base = no_brackets.trim();
    for sep in [" - ", " — ", " – "] {
        if let Some((head, _)) = base.split_once(sep)
            && !head.trim().is_empty()
        {
            base = head.trim();
        }
    }
    let lower = base.to_ascii_lowercase();
    for feat in [" feat.", " feat ", " ft.", " ft "] {
        if let Some(idx) = lower.find(feat)
            && !base[..idx].trim().is_empty()
        {
            return base[..idx].trim().to_owned();
        }
    }
    base.to_owned()
}

pub(crate) fn normalize_clean(input: &str) -> String {
    let cleaned = normalize_full(&strip_title_suffixes(input));
    if cleaned.is_empty() {
        normalize_full(input)
    } else {
        cleaned
    }
}

fn compact_text(input: &str) -> String {
    input.chars().filter(|c| !c.is_whitespace()).collect()
}

pub(crate) fn split_artist_tokens(input: &str) -> Vec<String> {
    let normalized_seps = input
        .replace(['/', '、', ',', '，', '&', ';', '×'], "\n")
        .replace(" - ", "\n")
        .replace(" feat. ", "\n")
        .replace(" Feat. ", "\n")
        .replace(" ft. ", "\n")
        .replace(" Ft. ", "\n");
    normalized_seps
        .lines()
        .map(normalize_clean)
        .filter(|tok| !tok.is_empty() && tok != "未知艺术家")
        .collect()
}

fn contains_token_or_phrase(normalized_full: &str, tokens: &[&str], needle: &str) -> bool {
    if needle.contains(' ') {
        normalized_full.contains(needle)
    } else {
        tokens.contains(&needle)
    }
}

/// Precomputed normalized query metadata shared across all candidates in a search batch.
pub(crate) struct PreparedQuery {
    duration_ms: Option<u64>,
    title_clean: String,
    title_full: String,
    title_clean_compact: String,
    title_full_compact: String,
    title_tokens: Vec<String>,
    artists: Vec<String>,
    variant_full: String,
    variant_tokens: Vec<String>,
    variant_lower: String,
}

impl PreparedQuery {
    pub(crate) fn new(query: &TrackQuery) -> Self {
        let title_clean = normalize_clean(&query.title);
        let title_full = normalize_full(&query.title);
        let title_clean_compact = compact_text(&title_clean);
        let title_full_compact = compact_text(&title_full);
        let title_tokens = title_full.split_whitespace().map(str::to_owned).collect();
        let artists = split_artist_tokens(&query.artist);

        let query_raw = match query.album.as_deref() {
            Some(album) if !album.trim().is_empty() => format!("{} {album}", query.title),
            _ => query.title.clone(),
        };
        let variant_full = normalize_full(&query_raw);
        let variant_tokens = variant_full.split_whitespace().map(str::to_owned).collect();
        let variant_lower = query_raw.to_lowercase();

        Self {
            duration_ms: query.duration_ms.filter(|&d| d > 0),
            title_clean,
            title_full,
            title_clean_compact,
            title_full_compact,
            title_tokens,
            artists,
            variant_full,
            variant_tokens,
            variant_lower,
        }
    }

    pub(crate) fn version_penalty(&self, candidate_title: &str) -> i32 {
        let c_full = normalize_full(candidate_title);
        let c_tokens: Vec<&str> = c_full.split_whitespace().collect();
        let c_lower = candidate_title.to_lowercase();

        let mut unmatched_major = 0usize;
        for kw in MAJOR_VARIANT_WORDS.split_whitespace() {
            if c_tokens.contains(&kw) && !self.variant_tokens.iter().any(|qt| qt == kw) {
                unmatched_major += 1;
            }
        }
        for phrase in MAJOR_VARIANT_PHRASES {
            if c_full.contains(phrase) && !self.variant_full.contains(phrase) {
                unmatched_major += 1;
            }
        }
        for cjk in MAJOR_VARIANT_CJK.split_whitespace() {
            if c_lower.contains(cjk) && !self.variant_lower.contains(cjk) {
                unmatched_major += 1;
            }
        }

        let mut penalty = if unmatched_major > 0 {
            -100 - ((unmatched_major - 1) as i32) * 25
        } else {
            0
        };
        for tag in MINOR_EDITION_TAGS {
            if contains_token_or_phrase(&c_full, &c_tokens, tag)
                && !contains_token_or_phrase_owned(&self.variant_full, &self.variant_tokens, tag)
            {
                penalty -= 15;
            }
        }
        penalty
    }

    pub(crate) fn score_candidate(
        &self,
        title: &str,
        artists: &[&str],
        duration_ms: Option<u64>,
    ) -> Option<i32> {
        let dur_bonus = match (self.duration_ms, duration_ms.filter(|&d| d > 0)) {
            (Some(q_ms), Some(c_ms)) => {
                let diff = q_ms.abs_diff(c_ms);
                if diff > 15_000 {
                    return None;
                }
                if diff <= 5_000 {
                    40 + ((5_000 - diff) * 20 / 5_000) as i32
                } else {
                    -35
                }
            }
            _ => 0,
        };

        if self.title_clean.is_empty() {
            return None;
        }
        let c_clean = normalize_clean(title);
        if c_clean.is_empty() {
            return None;
        }
        let c_full = normalize_full(title);
        let c_c_cmp = compact_text(&c_clean);
        let c_f_cmp = compact_text(&c_full);

        let mut score = if self.title_clean == c_clean || self.title_clean_compact == c_c_cmp {
            120
        } else if c_clean.contains(&self.title_clean)
            || self.title_clean.contains(&c_clean)
            || c_c_cmp.contains(&self.title_clean_compact)
            || self.title_clean_compact.contains(&c_c_cmp)
        {
            85
        } else if c_full.contains(&self.title_clean)
            || self.title_full.contains(&c_clean)
            || c_f_cmp.contains(&self.title_clean_compact)
            || self.title_full_compact.contains(&c_c_cmp)
        {
            70
        } else {
            let c_tokens: Vec<&str> = c_full.split_whitespace().collect();
            let hits = self
                .title_tokens
                .iter()
                .filter(|qt| c_tokens.contains(&qt.as_str()))
                .count();
            if !self.title_tokens.is_empty() && hits > 0 && hits * 2 >= self.title_tokens.len() {
                45
            } else {
                return None;
            }
        };

        if self.title_full == c_full {
            score += 10;
        }

        if !self.artists.is_empty() {
            let c_artists: Vec<String> = artists
                .iter()
                .flat_map(|a| split_artist_tokens(a))
                .collect();
            let exact_artist = self.artists.iter().any(|qa| c_artists.contains(qa));
            let partial_artist = self.artists.iter().any(|qa| {
                c_artists
                    .iter()
                    .any(|ca| ca.contains(qa) || qa.contains(ca))
            });
            let feat_in_title = self.artists.iter().any(|qa| c_full.contains(qa));
            score += if exact_artist {
                60
            } else if partial_artist {
                40
            } else if feat_in_title {
                25
            } else {
                0
            };
        }

        Some(score + dur_bonus + self.version_penalty(title))
    }
}

fn contains_token_or_phrase_owned(normalized_full: &str, tokens: &[String], needle: &str) -> bool {
    if needle.contains(' ') {
        normalized_full.contains(needle)
    } else {
        tokens.iter().any(|t| t == needle)
    }
}

/// Heavily penalizes non-studio variants (`Live`, `Remix`, `Cover`, `DJ`, `伴奏`, etc.)
/// unless the query title or album explicitly requests that variant.
#[cfg(test)]
pub(crate) fn version_penalty(query: &TrackQuery, candidate_title: &str) -> i32 {
    PreparedQuery::new(query).version_penalty(candidate_title)
}

/// Scores a search candidate using front-loaded duration checks, title/artist fit,
/// and non-studio variant penalties.
#[cfg(test)]
pub(crate) fn score_candidate(
    query: &TrackQuery,
    title: &str,
    artists: &[&str],
    duration_ms: Option<u64>,
) -> Option<i32> {
    PreparedQuery::new(query).score_candidate(title, artists, duration_ms)
}

#[cfg(test)]
#[path = "../../../../tests/lyrics/providers/scoring_tests.rs"]
mod tests;
