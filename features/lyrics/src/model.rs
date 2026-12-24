use serde::{Deserialize, Serialize};

/// Single timestamped lyric line with optional translated text.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricLine {
    pub start_ms: u64,
    pub original: String,
    pub translation: Option<String>,
}

impl LyricLine {
    /// Creates a new lyric line without a translation.
    pub fn new(start_ms: u64, original: impl Into<String>) -> Self {
        Self {
            start_ms,
            original: original.into(),
            translation: None,
        }
    }

    /// Attaches a translated lyric line.
    pub fn with_translation(mut self, translation: impl Into<String>) -> Self {
        self.translation = Some(translation.into());
        self
    }
}

/// Collection of time-sorted synchronized lyric lines with provider metadata.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SyncedLyrics {
    pub lines: Vec<LyricLine>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub track_duration_ms: Option<u64>,
}

impl SyncedLyrics {
    /// Wraps a sequence of time-sorted lyric lines.
    pub fn new(lines: Vec<LyricLine>) -> Self {
        Self {
            lines,
            source: String::new(),
            track_duration_ms: None,
        }
    }

    /// Records the provider name (`qqmusic`, `netease`, `lrclib`, etc.).
    pub fn with_source(mut self, source: impl Into<String>) -> Self {
        self.source = source.into();
        self
    }

    /// Records the matched track duration reported by the provider.
    pub fn with_track_duration_ms(mut self, duration_ms: Option<u64>) -> Self {
        self.track_duration_ms = duration_ms.filter(|&d| d > 0);
        self
    }

    /// Binary-searches the active `(index, line)` pair for the given playback position in milliseconds.
    pub fn active_line_index_at(&self, position_ms: u64) -> Option<(usize, &LyricLine)> {
        let idx = self
            .lines
            .partition_point(|line| line.start_ms <= position_ms)
            .checked_sub(1)?;
        self.lines.get(idx).map(|line| (idx, line))
    }

    /// Binary-searches the active lyric line for the given playback position in milliseconds.
    pub fn active_line_at(&self, position_ms: u64) -> Option<&LyricLine> {
        self.active_line_index_at(position_ms).map(|(_, line)| line)
    }

    /// Returns `true` when at least one line includes a non-empty translation.
    pub fn has_translation(&self) -> bool {
        self.lines.iter().any(|line| {
            line.translation
                .as_deref()
                .is_some_and(|t| !t.trim().is_empty())
        })
    }

    /// Checks whether the matched duration is within `max_diff_ms` of `expected_ms`.
    pub fn duration_matches(&self, expected_ms: Option<u64>, max_diff_ms: u64) -> bool {
        match (
            expected_ms.filter(|&d| d > 0),
            self.track_duration_ms.filter(|&d| d > 0),
        ) {
            (Some(a), Some(b)) => a.abs_diff(b) <= max_diff_ms,
            _ => true,
        }
    }
}

/// Metadata query passed to [`crate::providers::LyricProvider`] and [`crate::LyricEngine`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackQuery {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
}

impl TrackQuery {
    /// Builds a query from required track title and artist.
    pub fn new(title: impl Into<String>, artist: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            artist: artist.into(),
            album: None,
            duration_ms: None,
        }
    }

    /// Attaches an album filter hint.
    pub fn with_album(mut self, album: impl Into<String>) -> Self {
        self.album = Some(album.into());
        self
    }

    /// Attaches a track duration hint in milliseconds.
    pub fn with_duration_ms(mut self, duration_ms: u64) -> Self {
        self.duration_ms = (duration_ms > 0).then_some(duration_ms);
        self
    }

    /// Normalized lowercase title key for indexing and cache lookup.
    pub fn normalized_title(&self) -> String {
        normalize_key_part(&self.title)
    }

    /// Normalized lowercase artist key for indexing and cache lookup.
    pub fn normalized_artist(&self) -> String {
        normalize_key_part(&self.artist)
    }

    /// Coarse 2-second bucket used in the SQLite `(title_norm, artist_norm, duration_bucket)` index.
    pub fn duration_bucket(&self) -> i64 {
        self.duration_ms
            .filter(|&d| d > 0)
            .map_or(0, |d| ((d.saturating_add(1_000)) / 2_000) as i64)
    }

    /// Composite normalized cache primary key.
    pub fn cache_key(&self) -> String {
        format!(
            "{}::{}::{}",
            self.normalized_title(),
            self.normalized_artist(),
            self.duration_bucket()
        )
    }
}

fn normalize_key_part(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

#[cfg(test)]
#[path = "../../../tests/lyrics/model_tests.rs"]
mod tests;
