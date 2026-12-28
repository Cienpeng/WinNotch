use std::sync::Arc;
#[cfg(target_os = "windows")]
use std::time::Duration;

#[cfg(target_os = "windows")]
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};

#[cfg(target_os = "windows")]
use crate::MediaSmtcError;

#[cfg(target_os = "windows")]
const MAX_THUMBNAIL_BYTES: usize = 4 * 1024 * 1024;
#[cfg(target_os = "windows")]
const CHUNK_SIZE: u32 = 65_536;
#[cfg(target_os = "windows")]
const THUMBNAIL_IO_TIMEOUT: Duration = Duration::from_secs(3);

/// Builds a stable fingerprint for deduplicating track artwork fetches.
pub fn track_fingerprint(source_app_id: &str, title: &str, artist: &str, album: &str) -> String {
    format!(
        "{}\u{1f}{}\u{1f}{}\u{1f}{}",
        source_app_id.trim().to_ascii_lowercase(),
        title.trim(),
        artist.trim(),
        album.trim(),
    )
}

/// Returns `true` if at least one metadata field carries non-whitespace text.
pub fn has_meaningful_metadata(title: &str, artist: &str, album: &str) -> bool {
    !(title.trim().is_empty() && artist.trim().is_empty() && album.trim().is_empty())
}

/// Fingerprint-keyed album artwork cache that suppresses duplicate async stream reads.
#[derive(Debug, Default)]
pub struct ThumbnailCache {
    fingerprint: Option<String>,
    bytes: Option<Arc<[u8]>>,
    in_flight_fingerprint: Option<String>,
}

impl ThumbnailCache {
    /// Creates an empty thumbnail cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all cached artwork and in-flight markers.
    pub fn clear(&mut self) {
        self.fingerprint = None;
        self.bytes = None;
        self.in_flight_fingerprint = None;
    }

    /// Invalidates cached artwork when the active track fingerprint changes.
    pub fn on_track_changed(&mut self, fingerprint: &str) {
        if self.fingerprint.as_deref() != Some(fingerprint) {
            self.fingerprint = Some(fingerprint.to_owned());
            self.bytes = None;
            self.in_flight_fingerprint = None;
        }
    }

    /// Returns cached artwork bytes if the active track fingerprint matches (zero-copy `Arc` clone).
    pub fn current_bytes_for(&self, fingerprint: &str) -> Option<Arc<[u8]>> {
        if self.fingerprint.as_deref() == Some(fingerprint) {
            self.bytes.clone()
        } else {
            None
        }
    }

    /// Returns `true` when an async thumbnail fetch should be started for `fingerprint`.
    pub fn should_fetch(&self, fingerprint: &str, has_thumb_ref: bool) -> bool {
        if !has_thumb_ref {
            return false;
        }
        if self.in_flight_fingerprint.as_deref() == Some(fingerprint) {
            return false;
        }
        if self.fingerprint.as_deref() == Some(fingerprint) && self.bytes.is_some() {
            return false;
        }
        true
    }

    /// Marks `fingerprint` as currently fetching to avoid concurrent duplicate reads.
    pub fn mark_in_flight(&mut self, fingerprint: String) {
        self.in_flight_fingerprint = Some(fingerprint);
    }

    /// Clears the in-flight marker when a fetch finishes or fails for `fingerprint`.
    pub fn clear_in_flight(&mut self, fingerprint: &str) {
        if self.in_flight_fingerprint.as_deref() == Some(fingerprint) {
            self.in_flight_fingerprint = None;
        }
    }

    /// Stores decoded artwork bytes for `fingerprint`, ignoring empty payloads.
    pub fn store(&mut self, fingerprint: String, bytes: Option<Arc<[u8]>>) {
        let non_empty = bytes.filter(|b| !b.is_empty());
        if self.fingerprint.as_deref() == Some(fingerprint.as_str()) || self.fingerprint.is_none() {
            self.fingerprint = Some(fingerprint.clone());
            self.bytes = non_empty;
        }
        self.clear_in_flight(&fingerprint);
    }
}

/// Asynchronously reads an SMTC `IRandomAccessStreamReference` cover stream into memory.
///
/// Rejects oversized artwork (`> 4 MiB`) cleanly as `Ok(None)` instead of returning truncated
/// bytes, and enforces per-operation timeouts so hung players never stall thumbnail tracking.
#[cfg(target_os = "windows")]
pub async fn read_thumbnail_async(
    reference: IRandomAccessStreamReference,
) -> Result<Option<Arc<[u8]>>, MediaSmtcError> {
    let stream = tokio::time::timeout(THUMBNAIL_IO_TIMEOUT, reference.OpenReadAsync()?)
        .await
        .map_err(|_| {
            MediaSmtcError::WinRtError("SMTC thumbnail OpenReadAsync timed out".to_owned())
        })??;
    let declared_size = stream.Size().unwrap_or(0);
    if declared_size > MAX_THUMBNAIL_BYTES as u64 {
        tracing::debug!(
            declared_size,
            max = MAX_THUMBNAIL_BYTES,
            "[smtc-worker] skipping oversized thumbnail"
        );
        let _ = stream.Close();
        return Ok(None);
    }

    let initial_cap = usize::try_from(declared_size).unwrap_or(0);
    let mut out = Vec::with_capacity(initial_cap);

    let input = stream.GetInputStreamAt(0)?;
    let reader = DataReader::CreateDataReader(&input)?;
    let mut oversized = false;

    while out.len() < MAX_THUMBNAIL_BYTES {
        let remaining = (MAX_THUMBNAIL_BYTES - out.len()).min(CHUNK_SIZE as usize) as u32;
        let loaded =
            match tokio::time::timeout(THUMBNAIL_IO_TIMEOUT, reader.LoadAsync(remaining)?).await {
                Ok(res) => res?,
                Err(_) => {
                    let _ = reader.Close();
                    let _ = stream.Close();
                    return Err(MediaSmtcError::WinRtError(
                        "SMTC thumbnail LoadAsync timed out".to_owned(),
                    ));
                }
            };
        if loaded == 0 {
            break;
        }
        let start = out.len();
        out.resize(start + loaded as usize, 0);
        reader.ReadBytes(&mut out[start..])?;
    }

    if out.len() == MAX_THUMBNAIL_BYTES {
        // Probe for 1 additional byte to distinguish exact 4 MiB images from truncated streams.
        let extra = match tokio::time::timeout(THUMBNAIL_IO_TIMEOUT, reader.LoadAsync(1)?).await {
            Ok(Ok(n)) => n,
            Ok(Err(_)) | Err(_) => 0,
        };
        if extra > 0 {
            tracing::debug!(
                max = MAX_THUMBNAIL_BYTES,
                "[smtc-worker] dropping truncated thumbnail exceeding 4 MiB"
            );
            oversized = true;
        }
    }

    let _ = reader.Close();
    let _ = stream.Close();

    if oversized || out.is_empty() {
        Ok(None)
    } else {
        Ok(Some(Arc::from(out)))
    }
}

#[cfg(test)]
#[path = "../../../tests/media_smtc/thumbnail_tests.rs"]
mod tests;
