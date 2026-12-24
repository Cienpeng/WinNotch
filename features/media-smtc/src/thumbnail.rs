use std::sync::Arc;

#[cfg(target_os = "windows")]
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};

#[cfg(target_os = "windows")]
use crate::MediaSmtcError;

#[cfg(target_os = "windows")]
const MAX_THUMBNAIL_BYTES: usize = 4 * 1024 * 1024;
#[cfg(target_os = "windows")]
const CHUNK_SIZE: u32 = 65_536;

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
#[cfg(target_os = "windows")]
pub async fn read_thumbnail_async(
    reference: IRandomAccessStreamReference,
) -> Result<Option<Arc<[u8]>>, MediaSmtcError> {
    let stream = reference.OpenReadAsync()?.await?;
    let declared_size = stream.Size().unwrap_or(0);
    let initial_cap = usize::try_from(declared_size.min(MAX_THUMBNAIL_BYTES as u64)).unwrap_or(0);
    let mut out = Vec::with_capacity(initial_cap);

    let input = stream.GetInputStreamAt(0)?;
    let reader = DataReader::CreateDataReader(&input)?;

    while out.len() < MAX_THUMBNAIL_BYTES {
        let remaining = (MAX_THUMBNAIL_BYTES - out.len()).min(CHUNK_SIZE as usize) as u32;
        let loaded = reader.LoadAsync(remaining)?.await?;
        if loaded == 0 {
            break;
        }
        let start = out.len();
        out.resize(start + loaded as usize, 0);
        reader.ReadBytes(&mut out[start..])?;
    }

    let _ = reader.Close();
    let _ = stream.Close();

    if out.is_empty() {
        Ok(None)
    } else {
        Ok(Some(Arc::from(out)))
    }
}

#[cfg(test)]
#[path = "../../../tests/media_smtc/thumbnail_tests.rs"]
mod tests;
