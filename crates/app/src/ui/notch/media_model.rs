use std::sync::Arc;
#[cfg(debug_assertions)]
use std::time::Duration;
use std::time::Instant;

use gpui_kit::{Image, SharedString};
use lyrics::{MAX_DURATION_DIFF_MS, TrackLyricsState};
#[cfg(debug_assertions)]
use media_smtc::PlaybackStatus;
use media_smtc::{MediaSnapshot, friendly_app_name};

#[cfg(debug_assertions)]
use crate::theme::MOCK_LYRIC_INTERVAL_SECS;

#[cfg(debug_assertions)]
use super::lyrics_view::{MOCK_TRACK, MockPlaybackState};
use super::marquee::sanitize_single_line;

/// Render-ready media presentation derived either from live SMTC or Debug Mock playback.
/// All text fields use [`SharedString`] and pre-sanitized single-line strings to keep hot render paths allocation-free.
pub(super) struct ActiveMediaDisplay {
    pub(super) title: SharedString,
    pub(super) artist: SharedString,
    pub(super) primary_line: SharedString,
    pub(super) secondary_line: Option<SharedString>,
    pub(super) expanded_detail: SharedString,
    pub(super) line_key: SharedString,
    pub(super) line_duration_ms: Option<u64>,
    pub(super) source_label: SharedString,
    pub(super) elapsed_ms: u64,
    pub(super) duration_ms: u64,
    pub(super) cover_image: Option<Arc<Image>>,
}

/// Cache key determining whether [`ActiveMediaDisplay`] needs to be rebuilt.
#[derive(Default, PartialEq, Eq)]
pub(super) struct MediaCacheKey {
    track_fp: String,
    lyrics_ptr: usize,
    line_index: Option<usize>,
    mock_active: bool,
    mock_lyric_idx: usize,
    has_cover: bool,
    cover_ptr: usize,
    duration_ms: u64,
    has_lyrics: bool,
}

/// Holds a cached [`ActiveMediaDisplay`] and rebuilds only when track, lyric line, or cover changes.
pub(super) struct CachedMediaDisplay {
    key: Option<MediaCacheKey>,
    is_empty: bool,
    display: ActiveMediaDisplay,
}

impl Default for CachedMediaDisplay {
    fn default() -> Self {
        Self {
            key: None,
            is_empty: true,
            display: empty_live_display(),
        }
    }
}

impl CachedMediaDisplay {
    pub(super) fn current(&self) -> &ActiveMediaDisplay {
        &self.display
    }

    pub(super) fn invalidate(&mut self) {
        self.key = None;
    }

    /// Immediately clears both the cache key and the rendered display snapshot (including cover `Arc`).
    pub(super) fn clear(&mut self) {
        self.key = None;
        if !self.is_empty {
            self.is_empty = true;
            self.display = empty_live_display();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn get_or_update(
        &mut self,
        enabled: bool,
        live_media: &media_smtc::MediaSessionState,
        live_lyrics: &TrackLyricsState,
        cover_image: Option<Arc<Image>>,
        #[cfg(debug_assertions)] debug_override_active: bool,
        #[cfg(debug_assertions)] mock_media: &MockPlaybackState,
        now: Instant,
    ) -> &ActiveMediaDisplay {
        if !enabled {
            self.clear();
            return &self.display;
        }

        #[cfg(debug_assertions)]
        if debug_override_active {
            let mock_idx = mock_media.lyric_index();
            let needs_rebuild = self
                .key
                .as_ref()
                .is_none_or(|k| !k.mock_active || k.mock_lyric_idx != mock_idx);
            if needs_rebuild {
                self.display = from_mock(mock_media);
                self.is_empty = false;
                self.key = Some(MediaCacheKey {
                    mock_active: true,
                    mock_lyric_idx: mock_idx,
                    ..MediaCacheKey::default()
                });
            } else {
                self.display.elapsed_ms = u64::from(mock_media.elapsed_secs()) * 1000;
            }
            return &self.display;
        }

        let media_smtc::MediaSessionState::Active(snapshot) = live_media else {
            self.clear();
            return &self.display;
        };

        let elapsed_ms = snapshot.current_position_ms(now);
        let duration_ms = snapshot.duration_ms();
        let expected_dur = (duration_ms > 0).then_some(duration_ms);
        let track_fp = snapshot.track_fingerprint();
        let (lyrics_ptr, line_index, has_lyrics) = match live_lyrics {
            TrackLyricsState::Ready {
                fingerprint,
                lyrics,
            } if fingerprint == track_fp
                && lyrics.duration_matches(expected_dur, MAX_DURATION_DIFF_MS) =>
            {
                (
                    Arc::as_ptr(lyrics) as usize,
                    lyrics.active_line_index_at(elapsed_ms).map(|(i, _)| i),
                    true,
                )
            }
            _ => (0, None, false),
        };
        let (has_cover, cover_ptr) = cover_image
            .as_ref()
            .map_or((false, 0), |img| (true, Arc::as_ptr(img) as usize));

        let same_key = self.key.as_ref().is_some_and(|k| {
            !k.mock_active
                && k.track_fp == track_fp
                && k.lyrics_ptr == lyrics_ptr
                && k.line_index == line_index
                && k.has_cover == has_cover
                && k.cover_ptr == cover_ptr
                && k.duration_ms == duration_ms
                && k.has_lyrics == has_lyrics
        });

        if same_key {
            self.display.elapsed_ms = elapsed_ms;
            return &self.display;
        }

        self.display = from_live_snapshot(snapshot, live_lyrics, cover_image, now);
        self.is_empty = false;
        self.key = Some(MediaCacheKey {
            track_fp: track_fp.to_owned(),
            lyrics_ptr,
            line_index,
            mock_active: false,
            mock_lyric_idx: 0,
            has_cover,
            cover_ptr,
            duration_ms,
            has_lyrics,
        });
        &self.display
    }
}

/// Converts a live SMTC [`MediaSnapshot`] and [`TrackLyricsState`] into [`ActiveMediaDisplay`].
pub(super) fn from_live_snapshot(
    snapshot: &MediaSnapshot,
    live_lyrics: &TrackLyricsState,
    cover_image: Option<Arc<Image>>,
    now: Instant,
) -> ActiveMediaDisplay {
    let title = fallback_non_empty(snapshot.title(), "未知曲目");
    let artist = fallback_non_empty(snapshot.artist(), "未知艺术家");
    let album = SharedString::from(sanitize_single_line(snapshot.album().trim()));
    let source_label = SharedString::from(friendly_app_name(snapshot.source_app_id()));
    let elapsed_ms = snapshot.current_position_ms(now);
    let duration_ms = snapshot.duration_ms();
    let expected_dur = (duration_ms > 0).then_some(duration_ms);
    let track_fp = snapshot.track_fingerprint();

    let (
        primary_line,
        secondary_line,
        expanded_detail,
        display_duration_ms,
        line_key,
        line_duration_ms,
    ) = match live_lyrics {
        TrackLyricsState::Ready {
            fingerprint,
            lyrics,
        } if fingerprint == track_fp
            && lyrics.duration_matches(expected_dur, MAX_DURATION_DIFF_MS) =>
        {
            let resolved_dur = if duration_ms > 0 {
                duration_ms
            } else {
                lyrics.track_duration_ms.unwrap_or(0)
            };
            if let Some((idx, line)) = lyrics.active_line_index_at(elapsed_ms) {
                let primary = SharedString::from(sanitize_single_line(&line.original));
                let trans = line
                    .translation
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(|t| SharedString::from(sanitize_single_line(t)));
                let line_dur = lyrics
                    .lines
                    .get(idx + 1)
                    .map(|next| next.start_ms.saturating_sub(line.start_ms))
                    .filter(|&d| d > 0)
                    .or_else(|| {
                        (resolved_dur > line.start_ms).then_some(resolved_dur - line.start_ms)
                    });
                (
                    primary.clone(),
                    trans,
                    primary,
                    resolved_dur,
                    SharedString::from(format!("{track_fp}#{idx}")),
                    line_dur,
                )
            } else {
                (
                    format_track_fallback(&title, &artist),
                    None,
                    album,
                    resolved_dur,
                    SharedString::from(format!("{track_fp}#fallback")),
                    None,
                )
            }
        }
        _ => (
            format_track_fallback(&title, &artist),
            None,
            album,
            duration_ms,
            SharedString::from(format!("{track_fp}#fallback")),
            None,
        ),
    };

    ActiveMediaDisplay {
        title,
        artist,
        primary_line,
        secondary_line,
        expanded_detail,
        line_key,
        line_duration_ms,
        source_label,
        elapsed_ms,
        duration_ms: display_duration_ms,
        cover_image,
    }
}

/// Throttled per-track / per-second render diagnostics verifying `pos_ms` and lyric matching.
#[cfg(debug_assertions)]
#[derive(Default)]
pub(super) struct LyricRenderDiagTracker {
    last_fingerprint: Option<String>,
    last_ready: bool,
    last_logged_at: Option<Instant>,
}

#[cfg(debug_assertions)]
impl LyricRenderDiagTracker {
    pub(super) fn maybe_log(
        &mut self,
        snapshot: &MediaSnapshot,
        live_lyrics: &TrackLyricsState,
        now: Instant,
    ) {
        let fp = snapshot.track_fingerprint();
        let ready = matches!(live_lyrics, TrackLyricsState::Ready { .. });
        let changed =
            self.last_fingerprint.as_deref() != Some(fp) || (!self.last_ready && ready);
        let interval_due = self
            .last_logged_at
            .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(1));
        if !changed && !(snapshot.status() == PlaybackStatus::Playing && interval_due) {
            return;
        }
        self.last_fingerprint = Some(fp.to_owned());
        self.last_ready = ready;
        self.last_logged_at = Some(now);

        let pos_ms = snapshot.current_position_ms(now);
        let smtc_dur_ms = snapshot.duration_ms();
        let expected_dur = (smtc_dur_ms > 0).then_some(smtc_dur_ms);
        match live_lyrics {
            TrackLyricsState::Ready {
                fingerprint,
                lyrics,
            } => {
                let fp_match = fingerprint == fp;
                let dur_ok = lyrics.duration_matches(expected_dur, MAX_DURATION_DIFF_MS);
                let l0 = lyrics
                    .lines
                    .first()
                    .map(|l| (l.start_ms, l.original.as_str()));
                let l1 = lyrics
                    .lines
                    .get(1)
                    .map(|l| (l.start_ms, l.original.as_str()));
                let matched = lyrics.active_line_index_at(pos_ms);
                tracing::debug!(
                    pos_ms,
                    smtc_dur_ms,
                    source = %lyrics.source,
                    lyric_dur_ms = lyrics.track_duration_ms.unwrap_or(0),
                    status = ?snapshot.status(),
                    fp_match,
                    dur_ok,
                    total_lines = lyrics.lines.len(),
                    line0 = ?l0,
                    line1 = ?l1,
                    matched_idx = ?matched.map(|(i, _)| i),
                    matched_text = ?matched.map(|(_, l)| l.original.as_str()),
                    "[notch-ui] lyric render diag"
                );
            }
            state => {
                tracing::debug!(
                    pos_ms,
                    smtc_dur_ms,
                    status = ?snapshot.status(),
                    lyric_state = ?state,
                    "[notch-ui] lyric render diag (not ready)"
                );
            }
        }
    }
}

/// Converts Step 1.3 [`MockPlaybackState`] into [`ActiveMediaDisplay`] for Debug Mock overrides.
#[cfg(debug_assertions)]
pub(super) fn from_mock(mock: &MockPlaybackState) -> ActiveMediaDisplay {
    let lyric = mock.current_lyric();
    let orig = SharedString::new_static(lyric.original);
    ActiveMediaDisplay {
        title: SharedString::new_static(MOCK_TRACK.title),
        artist: SharedString::new_static(MOCK_TRACK.artist),
        primary_line: orig.clone(),
        secondary_line: Some(SharedString::new_static(lyric.translation)),
        expanded_detail: orig,
        line_key: SharedString::from(format!("mock#{}", mock.lyric_index())),
        line_duration_ms: Some(MOCK_LYRIC_INTERVAL_SECS * 1_000),
        source_label: SharedString::new_static("Mock 媒体"),
        elapsed_ms: u64::from(mock.elapsed_secs()) * 1000,
        duration_ms: u64::from(MOCK_TRACK.duration_secs) * 1000,
        cover_image: None,
    }
}

/// Neutral placeholder display used briefly if live SMTC snapshot is transitioning.
pub(super) fn empty_live_display() -> ActiveMediaDisplay {
    ActiveMediaDisplay {
        title: SharedString::new_static("未知曲目"),
        artist: SharedString::new_static("未知艺术家"),
        primary_line: SharedString::new_static("未知曲目"),
        secondary_line: None,
        expanded_detail: SharedString::new_static(""),
        line_key: SharedString::new_static("empty"),
        line_duration_ms: None,
        source_label: SharedString::new_static("媒体会话"),
        elapsed_ms: 0,
        duration_ms: 0,
        cover_image: None,
    }
}

fn format_track_fallback(title: &SharedString, artist: &SharedString) -> SharedString {
    if artist.as_ref() == "未知艺术家" || artist.trim().is_empty() {
        title.clone()
    } else {
        SharedString::from(format!("{title} - {artist}"))
    }
}

fn fallback_non_empty(value: &str, default_text: &'static str) -> SharedString {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        SharedString::new_static(default_text)
    } else {
        SharedString::from(sanitize_single_line(trimmed))
    }
}

#[cfg(test)]
#[path = "../../../../../tests/app/ui/notch/media_model_tests.rs"]
mod tests;
