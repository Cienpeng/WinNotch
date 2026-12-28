use std::sync::Arc;
use std::time::Instant;

use crate::thumbnail;
use crate::timeline::{self, MediaTimeline};

const DEFAULT_RATE_X1000: u32 = 1000;

/// Playback state reported by an active SMTC session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackStatus {
    Playing,
    #[default]
    Paused,
    Stopped,
}

/// Immutable snapshot of the currently bound media session.
#[derive(Debug, Clone, Eq)]
pub struct MediaSnapshot {
    source_app_id: String,
    title: String,
    artist: String,
    album: String,
    track_fingerprint: Arc<str>,
    thumbnail_bytes: Option<Arc<[u8]>>,
    status: PlaybackStatus,
    duration_ms: u64,
    position_ms: u64,
    playback_rate_x1000: u32,
    timeline_anchor: Option<Instant>,
}

impl PartialEq for MediaSnapshot {
    fn eq(&self, other: &Self) -> bool {
        let thumbs_eq = match (&self.thumbnail_bytes, &other.thumbnail_bytes) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            _ => false,
        };
        self.source_app_id == other.source_app_id
            && self.title == other.title
            && self.artist == other.artist
            && self.album == other.album
            && self.status == other.status
            && self.duration_ms == other.duration_ms
            && self.position_ms == other.position_ms
            && self.playback_rate_x1000 == other.playback_rate_x1000
            && thumbs_eq
    }
}

impl MediaSnapshot {
    /// Creates a minimal snapshot for the given source app, track title, and artist.
    pub fn new(
        source_app_id: impl Into<String>,
        title: impl Into<String>,
        artist: impl Into<String>,
    ) -> Self {
        let source_app_id = source_app_id.into();
        let title = title.into();
        let artist = artist.into();
        let track_fingerprint = Arc::from(thumbnail::track_fingerprint(
            &source_app_id,
            &title,
            &artist,
            "",
        ));
        Self {
            source_app_id,
            title,
            artist,
            album: String::new(),
            track_fingerprint,
            thumbnail_bytes: None,
            status: PlaybackStatus::Paused,
            duration_ms: 0,
            position_ms: 0,
            playback_rate_x1000: DEFAULT_RATE_X1000,
            timeline_anchor: None,
        }
    }

    /// Sets the album name.
    pub fn with_album(mut self, album: impl Into<String>) -> Self {
        self.album = album.into();
        self.track_fingerprint = Arc::from(thumbnail::track_fingerprint(
            &self.source_app_id,
            &self.title,
            &self.artist,
            &self.album,
        ));
        self
    }

    /// Sets the raw encoded album artwork bytes (shared via `Arc<[u8]>`).
    pub fn with_thumbnail_bytes(mut self, bytes: impl Into<Arc<[u8]>>) -> Self {
        self.thumbnail_bytes = Some(bytes.into());
        self
    }

    /// Sets optional raw encoded album artwork bytes (shared via `Arc<[u8]>`).
    pub fn with_optional_thumbnail_bytes(mut self, bytes: Option<Arc<[u8]>>) -> Self {
        self.thumbnail_bytes = bytes;
        self
    }

    /// Sets the current playback status.
    pub fn with_status(mut self, status: PlaybackStatus) -> Self {
        self.status = status;
        self
    }

    /// Sets the total track duration in milliseconds.
    pub fn with_duration_ms(mut self, duration_ms: u64) -> Self {
        self.duration_ms = duration_ms;
        self
    }

    /// Sets the baseline playback position in milliseconds.
    pub fn with_position_ms(mut self, position_ms: u64) -> Self {
        self.position_ms = position_ms;
        self
    }

    /// Sets the sanitized playback speed multiplier (default `1.0`).
    pub fn with_playback_rate(mut self, rate: f64) -> Self {
        let sanitized = timeline::sanitize_playback_rate(rate);
        self.playback_rate_x1000 = (sanitized * 1000.0).round() as u32;
        self
    }

    /// Sets the monotonic `Instant` when `position_ms` was captured.
    pub fn with_timeline_anchor(mut self, anchor: Instant) -> Self {
        self.timeline_anchor = Some(anchor);
        self
    }

    /// Returns the source application AUMID.
    pub fn source_app_id(&self) -> &str {
        &self.source_app_id
    }

    /// Returns the track title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Returns the artist display name.
    pub fn artist(&self) -> &str {
        &self.artist
    }

    /// Returns the album title.
    pub fn album(&self) -> &str {
        &self.album
    }

    /// Returns the optional encoded album artwork bytes.
    pub fn thumbnail_bytes(&self) -> Option<&[u8]> {
        self.thumbnail_bytes.as_deref()
    }

    /// Returns the current playback status.
    pub fn status(&self) -> PlaybackStatus {
        self.status
    }

    /// Returns the total track duration in milliseconds.
    pub fn duration_ms(&self) -> u64 {
        self.duration_ms
    }

    /// Returns the baseline playback position in milliseconds.
    pub fn position_ms(&self) -> u64 {
        self.position_ms
    }

    /// Returns the playback speed multiplier.
    pub fn playback_rate(&self) -> f64 {
        self.playback_rate_x1000 as f64 / 1000.0
    }

    /// Returns the monotonic anchor timestamp if recorded.
    pub fn timeline_anchor(&self) -> Option<Instant> {
        self.timeline_anchor
    }

    /// Builds a [`MediaTimeline`] helper from this snapshot.
    pub fn timeline(&self) -> MediaTimeline {
        MediaTimeline::new(
            self.position_ms,
            self.duration_ms,
            self.playback_rate(),
            self.status,
            self.timeline_anchor.unwrap_or_else(Instant::now),
        )
    }

    /// Estimates the current playback position in milliseconds at `now`.
    pub fn current_position_ms(&self, now: Instant) -> u64 {
        if let Some(anchor) = self.timeline_anchor {
            MediaTimeline::new(
                self.position_ms,
                self.duration_ms,
                self.playback_rate(),
                self.status,
                anchor,
            )
            .estimated_position_ms(now)
        } else if self.duration_ms == 0 {
            self.position_ms
        } else {
            self.position_ms.min(self.duration_ms)
        }
    }

    /// Returns the cached stable track fingerprint for thumbnail and lyrics deduplication.
    pub fn track_fingerprint(&self) -> &str {
        &self.track_fingerprint
    }
}

/// Lifetime state of the monitored SMTC media session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum MediaSessionState {
    #[default]
    NoSession,
    Active(MediaSnapshot),
}

impl MediaSessionState {
    /// Returns `true` when an active media session exists (playing or paused).
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Active(_))
    }
}

#[cfg(test)]
#[path = "../../../tests/media_smtc/model_tests.rs"]
mod tests;
