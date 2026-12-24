use serde::Deserialize;

use crate::validate::sanitize_and_validate;
use crate::{LyricsError, SyncedLyrics, TrackQuery, parser};

use super::{
    LyricFuture, LyricProvider, MAX_CANDIDATES_TO_TRY, PreparedQuery, build_http_client,
    build_search_keywords, provider_err,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrcLibRecord {
    #[serde(default)]
    track_name: String,
    #[serde(default)]
    artist_name: String,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    synced_lyrics: Option<String>,
}

/// Open-source LRCLIB REST provider (strong coverage for English / Japanese / fallback tracks).
pub struct LrcLibProvider {
    client: reqwest::Client,
}

impl LrcLibProvider {
    /// Creates a [`LrcLibProvider`] sharing a pooled HTTPS client.
    pub fn with_client(client: reqwest::Client) -> Self {
        Self { client }
    }

    /// Creates an [`LrcLibProvider`] with its own pooled HTTPS client.
    pub fn new() -> Result<Self, LyricsError> {
        Ok(Self::with_client(build_http_client()?))
    }

    async fn fetch_inner(&self, query: &TrackQuery) -> Result<Option<SyncedLyrics>, LyricsError> {
        if query.title.trim().is_empty() {
            return Ok(None);
        }

        if let Some(exact) = self.fetch_exact(query).await? {
            return Ok(Some(exact));
        }
        self.search_fallback(query).await
    }

    async fn fetch_exact(&self, query: &TrackQuery) -> Result<Option<SyncedLyrics>, LyricsError> {
        let mut params = vec![
            ("track_name", query.title.trim().to_owned()),
            ("artist_name", query.artist.trim().to_owned()),
        ];
        if let Some(album) = query
            .album
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            params.push(("album_name", album.to_owned()));
        }
        if let Some(dur_ms) = query.duration_ms.filter(|&d| d > 0) {
            params.push(("duration", ((dur_ms + 500) / 1_000).to_string()));
        }

        let resp = self
            .client
            .get("https://lrclib.net/api/get")
            .query(&params)
            .send()
            .await
            .map_err(provider_err)?;

        let status = resp.status();
        if !status.is_success() {
            tracing::debug!(%status, "[lyrics/lrclib] /api/get miss");
            return Ok(None);
        }
        let rec: LrcLibRecord = resp.json().await.map_err(provider_err)?;
        let Some(mut parsed) = record_to_lyrics(rec) else {
            return Ok(None);
        };
        match sanitize_and_validate(query, &mut parsed) {
            Ok(()) => {
                tracing::debug!(%status, lines = parsed.lines.len(), "[lyrics/lrclib] /api/get");
                Ok(Some(parsed))
            }
            Err(reason) => {
                tracing::debug!(%status, ?reason, "[lyrics/lrclib] /api/get rejected");
                Ok(None)
            }
        }
    }

    async fn search_fallback(
        &self,
        query: &TrackQuery,
    ) -> Result<Option<SyncedLyrics>, LyricsError> {
        for keyword in build_search_keywords(query).into_iter().take(2) {
            let resp = self
                .client
                .get("https://lrclib.net/api/search")
                .query(&[("q", keyword.as_str())])
                .send()
                .await
                .map_err(provider_err)?;

            let status = resp.status();
            if !status.is_success() {
                tracing::debug!(%status, keyword, "[lyrics/lrclib] /api/search failed");
                continue;
            }
            let records: Vec<LrcLibRecord> = resp.json().await.map_err(provider_err)?;
            let total = records.len();
            let prepared = PreparedQuery::new(query);
            let mut ranked: Vec<(i32, LrcLibRecord)> = records
                .into_iter()
                .filter_map(|rec| {
                    let synced = rec.synced_lyrics.as_deref()?.trim();
                    if synced.is_empty() {
                        return None;
                    }
                    let dur_ms = rec.duration.map(|s| (s * 1_000.0).round().max(0.0) as u64);
                    let artist_ref = [rec.artist_name.as_str()];
                    let score = prepared.score_candidate(&rec.track_name, &artist_ref, dur_ms)?;
                    Some((score, rec))
                })
                .collect();
            ranked.sort_by_key(|a| std::cmp::Reverse(a.0));

            for (_, rec) in ranked.into_iter().take(MAX_CANDIDATES_TO_TRY) {
                let track = rec.track_name.clone();
                let Some(mut lyrics) = record_to_lyrics(rec) else {
                    continue;
                };
                match sanitize_and_validate(query, &mut lyrics) {
                    Ok(()) => {
                        tracing::debug!(%status, keyword, total, lines = lyrics.lines.len(), "[lyrics/lrclib] /api/search hit");
                        return Ok(Some(lyrics));
                    }
                    Err(reason) => {
                        tracing::debug!(track, ?reason, "[lyrics/lrclib] candidate rejected");
                    }
                }
            }
            tracing::debug!(%status, keyword, total, "[lyrics/lrclib] /api/search miss");
        }
        Ok(None)
    }
}

impl LyricProvider for LrcLibProvider {
    fn name(&self) -> &'static str {
        "lrclib"
    }

    fn fetch<'a>(&'a self, query: &'a TrackQuery) -> LyricFuture<'a> {
        Box::pin(self.fetch_inner(query))
    }
}

fn record_to_lyrics(rec: LrcLibRecord) -> Option<SyncedLyrics> {
    let raw = rec.synced_lyrics?;
    let parsed = parser::merge_bilingual(&raw, None);
    if parsed.lines.is_empty() {
        return None;
    }
    let dur_ms = rec.duration.map(|s| (s * 1_000.0).round().max(0.0) as u64);
    Some(parsed.with_source("lrclib").with_track_duration_ms(dur_ms))
}
