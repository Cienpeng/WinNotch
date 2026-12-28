pub mod lrclib;
pub mod netease;
mod netease_crypto;
mod qq_crypto;
mod qq_des;
pub mod qqmusic;
pub(crate) mod scoring;

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use serde::de::DeserializeOwned;

use crate::validate::sanitize_and_validate;
use crate::{LyricsError, SyncedLyrics, TrackQuery};

pub use lrclib::LrcLibProvider;
pub use netease::NetEaseProvider;
pub use qqmusic::QqMusicProvider;
pub(crate) use scoring::{PreparedQuery, build_search_keywords};

pub(crate) const HTTP_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const MAX_CANDIDATES_TO_TRY: usize = 3;
pub(crate) const MAX_HTTP_BODY_BYTES: usize = 4 * 1024 * 1024;
pub(crate) const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/63.0.3239.132 Safari/537.36";

/// Boxed future returned by [`LyricProvider::fetch`].
pub type LyricFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<SyncedLyrics>, LyricsError>> + Send + 'a>>;

/// Asynchronous source of synchronized bilingual lyrics.
pub trait LyricProvider: Send + Sync {
    /// Human-readable provider identifier for logging and diagnostics.
    fn name(&self) -> &'static str;

    /// Fetches synchronized lyrics for the requested track, or `Ok(None)` when absent.
    fn fetch<'a>(&'a self, query: &'a TrackQuery) -> LyricFuture<'a>;
}

pub(crate) fn provider_err(err: impl std::fmt::Display) -> LyricsError {
    LyricsError::ProviderFailed(err.to_string())
}

pub(crate) fn finalize_ranked<T>(
    provider: &str,
    preview: &[String],
    mut ranked: Vec<(i32, T)>,
) -> Vec<T> {
    ranked.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    if ranked.is_empty() && !preview.is_empty() {
        tracing::debug!(provider, ?preview, "[lyrics] candidates rejected by scorer");
    }
    ranked.into_iter().map(|(_, item)| item).collect()
}

pub(crate) fn validate_provider_candidate(
    provider: &str,
    query: &TrackQuery,
    song_id: &str,
    title: &str,
    duration_ms: u64,
    parsed: SyncedLyrics,
) -> Option<SyncedLyrics> {
    if parsed.lines.is_empty() {
        return None;
    }
    let mut candidate = parsed
        .with_source(provider)
        .with_track_duration_ms((duration_ms > 0).then_some(duration_ms));
    match sanitize_and_validate(query, &mut candidate) {
        Ok(()) => Some(candidate),
        Err(reason) => {
            tracing::debug!(
                provider,
                song_id,
                title,
                ?reason,
                "[lyrics] candidate lyrics rejected"
            );
            None
        }
    }
}

/// Iterates keywords and evaluates up to [`MAX_CANDIDATES_TO_TRY`] unique ranked candidates.
pub(crate) async fn try_ranked_keywords<M, K, SearchFn, SearchFut, FetchFn, FetchFut>(
    provider_tag: &str,
    query: &TrackQuery,
    dedup_key: impl Fn(&M) -> K,
    mut search_kw: SearchFn,
    mut fetch_candidate: FetchFn,
) -> Result<Option<SyncedLyrics>, LyricsError>
where
    K: PartialEq,
    SearchFn: FnMut(String) -> SearchFut,
    SearchFut: Future<Output = Result<Vec<M>, LyricsError>>,
    FetchFn: FnMut(M) -> FetchFut,
    FetchFut: Future<Output = Result<Option<SyncedLyrics>, LyricsError>>,
{
    let mut seen = Vec::new();
    let mut attempts = 0usize;
    let mut any_search_ok = false;
    let mut last_err: Option<LyricsError> = None;
    for kw in build_search_keywords(query) {
        if attempts >= MAX_CANDIDATES_TO_TRY {
            break;
        }
        let songs = match search_kw(kw).await {
            Ok(list) => {
                any_search_ok = true;
                list
            }
            Err(err) => {
                tracing::debug!(
                    provider = provider_tag,
                    ?err,
                    "[lyrics] keyword search failed, continuing fallback"
                );
                last_err = Some(err);
                continue;
            }
        };
        for song in songs {
            if attempts >= MAX_CANDIDATES_TO_TRY {
                break;
            }
            let key = dedup_key(&song);
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            attempts += 1;
            match fetch_candidate(song).await {
                Ok(Some(valid)) => return Ok(Some(valid)),
                Ok(None) => {}
                Err(err) => {
                    tracing::debug!(
                        provider = provider_tag,
                        ?err,
                        "[lyrics] candidate fetch failed, trying next"
                    );
                    last_err = Some(err);
                }
            }
        }
    }
    if attempts == 0 {
        if !any_search_ok && let Some(err) = last_err {
            return Err(err);
        }
        tracing::debug!(title = %query.title.trim(), "[lyrics/{provider_tag}] no matching song found");
    }
    Ok(None)
}

pub(crate) async fn read_response_bytes_bounded(
    mut resp: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, LyricsError> {
    if let Some(len) = resp.content_length()
        && len > max_bytes as u64
    {
        return Err(LyricsError::ProviderFailed(format!(
            "HTTP response body {len} bytes exceeds limit {max_bytes}"
        )));
    }
    let initial_cap = resp
        .content_length()
        .and_then(|n| usize::try_from(n).ok())
        .map_or(0, |n| n.min(max_bytes));
    let mut out = Vec::with_capacity(initial_cap);
    while let Some(chunk) = resp.chunk().await.map_err(provider_err)? {
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return Err(LyricsError::ProviderFailed(format!(
                "HTTP response body exceeds limit {max_bytes}"
            )));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

pub(crate) async fn send_json<T: DeserializeOwned>(
    req: reqwest::RequestBuilder,
    tag: &str,
) -> Result<Option<(reqwest::StatusCode, T)>, LyricsError> {
    let resp = req.send().await.map_err(provider_err)?;
    let status = resp.status();
    if !status.is_success() {
        tracing::debug!(%status, tag, "[lyrics] HTTP request failed");
        return Ok(None);
    }
    let bytes = read_response_bytes_bounded(resp, MAX_HTTP_BODY_BYTES).await?;
    let parsed = serde_json::from_slice::<T>(&bytes).map_err(provider_err)?;
    Ok(Some((status, parsed)))
}

pub(crate) fn build_http_client() -> Result<reqwest::Client, LyricsError> {
    reqwest::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .user_agent(USER_AGENT)
        .build()
        .map_err(provider_err)
}
