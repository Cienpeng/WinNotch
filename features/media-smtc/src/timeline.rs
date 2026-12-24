use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::PlaybackStatus;

const TICKS_PER_MS: i64 = 10_000;
const UNIX_TO_WINDOWS_EPOCH_100NS: i128 = 116_444_736_000_000_000;
const MAX_REASONABLE_STALENESS_MS: u64 = 3_600_000;
const MIN_PLAYBACK_RATE: f64 = 0.25;
const MAX_PLAYBACK_RATE: f64 = 4.0;

/// Local millisecond-resolution playback timeline extrapolator.
///
/// Combines the latest SMTC baseline position, playback status, playback rate,
/// and a monotonic `Instant` anchor to advance playback smoothly between SMTC events.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MediaTimeline {
    baseline_position_ms: u64,
    duration_ms: u64,
    playback_rate: f64,
    status: PlaybackStatus,
    anchor: Instant,
}

impl MediaTimeline {
    /// Creates a new timeline clamped to `[0, duration_ms]` with a sanitized playback rate.
    pub fn new(
        baseline_position_ms: u64,
        duration_ms: u64,
        playback_rate: f64,
        status: PlaybackStatus,
        anchor: Instant,
    ) -> Self {
        Self {
            baseline_position_ms: clamp_opt_duration(baseline_position_ms, duration_ms),
            duration_ms,
            playback_rate: sanitize_playback_rate(playback_rate),
            status,
            anchor,
        }
    }

    /// Extrapolates the current playback position in milliseconds at `now`.
    /// When `duration_ms > 0`, clamps to `[0, duration_ms]`; when `duration_ms == 0`, extrapolates autonomously.
    pub fn estimated_position_ms(&self, now: Instant) -> u64 {
        match self.status {
            PlaybackStatus::Playing => {
                let elapsed_ms = now.saturating_duration_since(self.anchor).as_secs_f64()
                    * 1000.0
                    * self.playback_rate;
                let delta_ms = if elapsed_ms.is_finite() && elapsed_ms > 0.0 {
                    elapsed_ms.round() as u64
                } else {
                    0
                };
                clamp_opt_duration(
                    self.baseline_position_ms.saturating_add(delta_ms),
                    self.duration_ms,
                )
            }
            PlaybackStatus::Paused | PlaybackStatus::Stopped => {
                clamp_opt_duration(self.baseline_position_ms, self.duration_ms)
            }
        }
    }

    /// Returns normalized playback progress in `[0.0, 1.0]` at `now`.
    pub fn progress_ratio(&self, now: Instant) -> f32 {
        if self.duration_ms == 0 {
            return 0.0;
        }
        (self.estimated_position_ms(now) as f32 / self.duration_ms as f32).clamp(0.0, 1.0)
    }

    /// Returns the total track duration in milliseconds.
    pub fn duration_ms(&self) -> u64 {
        self.duration_ms
    }

    /// Returns the sanitized playback rate multiplier.
    pub fn playback_rate(&self) -> f64 {
        self.playback_rate
    }

    /// Returns the playback status associated with this timeline.
    pub fn status(&self) -> PlaybackStatus {
        self.status
    }

    /// Returns the clamped baseline position in milliseconds at `anchor`.
    pub fn baseline_position_ms(&self) -> u64 {
        self.baseline_position_ms
    }
}

/// Normalizes an optional/untrusted SMTC playback rate into `[0.25, 4.0]`, defaulting to `1.0`.
pub fn sanitize_playback_rate(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 {
        rate.clamp(MIN_PLAYBACK_RATE, MAX_PLAYBACK_RATE)
    } else {
        1.0
    }
}

/// Converts Windows `TimeSpan` 100-nanosecond ticks to non-negative milliseconds.
pub fn ticks_100ns_to_ms(ticks: i64) -> u64 {
    if ticks <= 0 {
        0
    } else {
        (ticks / TICKS_PER_MS) as u64
    }
}

/// Adjusts an SMTC timeline baseline using its `LastUpdatedTime` Windows FILETIME when playing.
pub fn adjust_baseline_for_filetime(
    baseline_ms: u64,
    duration_ms: u64,
    playback_rate: f64,
    status: PlaybackStatus,
    last_updated_filetime_100ns: i64,
    now_filetime_100ns: i64,
) -> u64 {
    let clamped = clamp_opt_duration(baseline_ms, duration_ms);
    if status != PlaybackStatus::Playing || last_updated_filetime_100ns <= 0 {
        return clamped;
    }

    let delta_100ns = now_filetime_100ns.saturating_sub(last_updated_filetime_100ns);
    if delta_100ns <= 0 {
        return clamped;
    }

    let staleness_ms = (delta_100ns as u64) / (TICKS_PER_MS as u64);
    let max_staleness = if duration_ms > 0 {
        duration_ms.max(MAX_REASONABLE_STALENESS_MS)
    } else {
        MAX_REASONABLE_STALENESS_MS
    };
    if staleness_ms > max_staleness {
        return clamped;
    }

    let rate = sanitize_playback_rate(playback_rate);
    let advance_ms = (staleness_ms as f64 * rate).round().max(0.0) as u64;
    clamp_opt_duration(clamped.saturating_add(advance_ms), duration_ms)
}

/// Returns the current system clock formatted as Windows FILETIME (100ns ticks since 1601-01-01).
pub fn current_windows_filetime_100ns() -> Option<i64> {
    let since_unix = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let unix_100ns =
        (since_unix.as_secs() as i128) * 10_000_000 + (since_unix.subsec_nanos() as i128 / 100);
    i64::try_from(unix_100ns + UNIX_TO_WINDOWS_EPOCH_100NS).ok()
}

fn clamp_opt_duration(position_ms: u64, duration_ms: u64) -> u64 {
    if duration_ms == 0 {
        position_ms
    } else {
        position_ms.min(duration_ms)
    }
}

#[cfg(test)]
#[path = "../../../tests/media_smtc/timeline_tests.rs"]
mod tests;
