use std::sync::Arc;
use std::time::Duration;

use crate::providers::{
    LrcLibProvider, LyricProvider, NetEaseProvider, QqMusicProvider, build_http_client,
};
use crate::{
    LyricCache, SyncedLyrics, TrackQuery, is_likely_non_chinese_lyrics, sanitize_and_validate,
};

const PROVIDER_TIMEOUT: Duration = Duration::from_secs(8);

/// Cache-first, bilingual-priority lyric engine with dirty-cache self-healing.
pub struct LyricEngine {
    cache: Option<Arc<LyricCache>>,
    providers: Vec<Arc<dyn LyricProvider>>,
}

impl LyricEngine {
    /// Creates an engine backed by `%LOCALAPPDATA%/WinNotch/lyrics.db`, one shared pooled
    /// HTTPS client, and pre-ordered providers (`qqmusic -> netease -> lrclib` fallback).
    pub fn with_default_providers() -> Self {
        let cache = match LyricCache::open_default() {
            Ok(cache) => Some(Arc::new(cache)),
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "failed to open SQLite lyric cache; continuing uncached"
                );
                None
            }
        };
        let mut providers: Vec<Arc<dyn LyricProvider>> = Vec::new();
        if let Ok(client) = build_http_client() {
            providers.push(Arc::new(QqMusicProvider::with_client(client.clone())));
            providers.push(Arc::new(NetEaseProvider::with_client(client.clone())));
            providers.push(Arc::new(LrcLibProvider::with_client(client)));
        }
        Self::with_components(cache, providers)
    }

    /// Creates an engine with explicit cache and pre-ordered provider list (primarily for testing).
    pub fn with_components(
        cache: Option<Arc<LyricCache>>,
        mut providers: Vec<Arc<dyn LyricProvider>>,
    ) -> Self {
        // Stable partition domestic bilingual providers ahead of `lrclib` fallback once at startup.
        providers.sort_by_key(|p| is_fallback_provider(p.name()));
        Self { cache, providers }
    }

    /// Returns a cloned handle to the underlying shared SQLite cache, if initialized.
    pub fn cache(&self) -> Option<Arc<LyricCache>> {
        self.cache.clone()
    }

    /// Clears all persisted cache rows through the engine's owned SQLite connection.
    pub fn clear_cache(&self) -> Result<usize, crate::LyricsError> {
        match &self.cache {
            Some(cache) => cache.clear_all(),
            None => Ok(0),
        }
    }

    /// Clears persisted cache rows off the async runtime thread via `spawn_blocking`.
    pub async fn clear_cache_async(&self) -> Result<usize, crate::LyricsError> {
        let Some(cache) = self.cache.clone() else {
            return Ok(0);
        };
        tokio::task::spawn_blocking(move || cache.clear_all())
            .await
            .map_err(|err| crate::LyricsError::CacheFailed(err.to_string()))?
    }

    /// Resolves validated synchronized lyrics with bilingual translation preference and fallback.
    pub async fn resolve(&self, query: &TrackQuery) -> Option<SyncedLyrics> {
        let title = query.title.trim();
        if title.is_empty() {
            return None;
        }
        let providers = &self.providers;
        let order: Vec<&str> = providers.iter().map(|p| p.name()).collect();
        tracing::debug!(
            title,
            artist = %query.artist.trim(),
            duration_ms = query.duration_ms.unwrap_or(0),
            ?order,
            "[lyrics] resolve start"
        );

        if let Some(cached) = self.try_read_cache(title, query).await {
            return Some(cached);
        }

        let mut fallback_untranslated: Option<SyncedLyrics> = None;
        for (idx, provider) in providers.iter().enumerate() {
            let name = provider.name();
            if fallback_untranslated.is_some() && is_fallback_provider(name) {
                break;
            }
            match tokio::time::timeout(PROVIDER_TIMEOUT, provider.fetch(query)).await {
                Ok(Ok(Some(lyrics))) => {
                    tracing::debug!(
                        provider = name,
                        lines = lyrics.lines.len(),
                        has_translation = lyrics.has_translation(),
                        track_duration_ms = lyrics.track_duration_ms.unwrap_or(0),
                        "[lyrics] provider hit"
                    );
                    if lyrics.has_translation() {
                        return Some(self.cache_and_return(query, lyrics).await);
                    }
                    if fallback_untranslated.is_none() {
                        let has_more_domestic = providers[idx + 1..]
                            .iter()
                            .any(|p| !is_fallback_provider(p.name()));
                        if !is_fallback_provider(name)
                            && has_more_domestic
                            && is_likely_non_chinese_lyrics(&lyrics)
                        {
                            tracing::debug!(
                                provider = name,
                                "[lyrics] non-Chinese hit lacks translation; probing next domestic provider"
                            );
                            fallback_untranslated = Some(lyrics);
                            continue;
                        }
                        return Some(self.cache_and_return(query, lyrics).await);
                    }
                }
                Ok(Ok(None)) => {
                    tracing::debug!(provider = name, lines = 0, "[lyrics] provider miss")
                }
                Ok(Err(err)) => tracing::debug!(provider = name, ?err, "[lyrics] provider error"),
                Err(_) => tracing::debug!(provider = name, "[lyrics] provider timed out"),
            }
        }

        if let Some(fallback) = fallback_untranslated {
            return Some(self.cache_and_return(query, fallback).await);
        }

        tracing::debug!(title, lines = 0, "[lyrics] resolve miss");
        None
    }

    async fn try_read_cache(&self, title: &str, query: &TrackQuery) -> Option<SyncedLyrics> {
        let cache = self.cache.clone()?;
        let query_owned = query.clone();
        let title_owned = title.to_owned();
        let res = tokio::task::spawn_blocking(move || {
            match cache.get_with_key(&query_owned) {
                Ok(Some((cache_key, mut cached))) => {
                    match sanitize_and_validate(&query_owned, &mut cached) {
                        Ok(()) => {
                            tracing::debug!(
                                title = %title_owned,
                                source = %cached.source,
                                lines = cached.lines.len(),
                                has_translation = cached.has_translation(),
                                "[lyrics] cache hit"
                            );
                            Some(cached)
                        }
                        Err(reason) => {
                            tracing::debug!(
                                %cache_key,
                                source = %cached.source,
                                ?reason,
                                "[lyrics] evicting dirty cache entry"
                            );
                            if let Err(err) = cache.delete_by_key(&cache_key) {
                                tracing::warn!(?err, "[lyrics] cache eviction failed");
                            }
                            None
                        }
                    }
                }
                Ok(None) => None,
                Err(err) => {
                    tracing::warn!(?err, "[lyrics] cache read failed");
                    None
                }
            }
        })
        .await;
        match res {
            Ok(opt) => opt,
            Err(err) => {
                tracing::warn!(?err, "[lyrics] cache read task failed");
                None
            }
        }
    }

    async fn cache_and_return(&self, query: &TrackQuery, lyrics: SyncedLyrics) -> SyncedLyrics {
        let Some(cache) = self.cache.clone() else {
            return lyrics;
        };
        let query_owned = query.clone();
        let lyrics_for_write = lyrics.clone();
        let res = tokio::task::spawn_blocking(move || {
            if let Err(err) = cache.put(&query_owned, &lyrics_for_write) {
                tracing::warn!(?err, "[lyrics] cache write failed");
            }
        })
        .await;
        if let Err(err) = res {
            tracing::warn!(?err, "[lyrics] cache write task failed");
        }
        lyrics
    }
}

fn is_fallback_provider(name: &str) -> bool {
    name.eq_ignore_ascii_case("lrclib")
}

#[cfg(test)]
#[path = "../../../tests/lyrics/engine_tests.rs"]
mod tests;
