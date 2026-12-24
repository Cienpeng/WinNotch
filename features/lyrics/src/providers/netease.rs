use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{LyricsError, SyncedLyrics, TrackQuery, parser};

use super::netease_crypto::encrypt_weapi;
use super::{
    LyricFuture, LyricProvider, PreparedQuery, build_http_client, finalize_ranked, send_json,
    try_ranked_keywords, validate_provider_candidate,
};

const NETEASE_REFERER: &str = "https://music.163.com/";
const NETEASE_COOKIE: &str = "NMTID=winnotch000000000001";

struct NetEaseMatch {
    song_id: u64,
    title: String,
    duration_ms: u64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct SearchSong {
    id: u64,
    name: String,
    ar: Vec<SearchArtist>,
    artists: Vec<SearchArtist>,
    dt: u64,
    duration: u64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct SearchArtist {
    name: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct LyricResponse {
    code: i64,
    lrc: Option<LyricStream>,
    tlyric: Option<LyricStream>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct SearchResultBody {
    songs: Vec<SearchSong>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct SearchResponse {
    code: Option<i64>,
    abroad: bool,
    result: SearchResultBody,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct LyricStream {
    lyric: String,
}

/// NetEase Cloud Music (`music.163.com`) `weapi` + REST bilingual lyric provider.
pub struct NetEaseProvider {
    client: reqwest::Client,
}

impl NetEaseProvider {
    /// Creates a [`NetEaseProvider`] sharing a pooled HTTPS client.
    pub fn with_client(client: reqwest::Client) -> Self {
        Self { client }
    }

    /// Creates a [`NetEaseProvider`] with its own pooled HTTPS client.
    pub fn new() -> Result<Self, LyricsError> {
        Ok(Self::with_client(build_http_client()?))
    }

    async fn fetch_inner(&self, query: &TrackQuery) -> Result<Option<SyncedLyrics>, LyricsError> {
        if query.title.trim().is_empty() {
            return Ok(None);
        }
        try_ranked_keywords(
            "netease",
            query,
            |s: &NetEaseMatch| s.song_id,
            |kw| async move { self.search_with_keyword(query, &kw).await },
            |song| async move { self.fetch_and_validate_candidate(query, &song).await },
        )
        .await
    }

    async fn fetch_and_validate_candidate(
        &self,
        query: &TrackQuery,
        song: &NetEaseMatch,
    ) -> Result<Option<SyncedLyrics>, LyricsError> {
        let mut lyric_resp = match self.fetch_lyric_weapi(song.song_id).await {
            Ok(resp) => resp,
            Err(err) => {
                tracing::debug!(
                    song_id = song.song_id,
                    ?err,
                    "[lyrics/netease] weapi err, trying REST"
                );
                None
            }
        };
        if lyric_resp
            .as_ref()
            .is_none_or(|r| r.lrc.as_ref().is_none_or(|l| l.lyric.trim().is_empty()))
        {
            lyric_resp = self.fetch_lyric_api(song.song_id).await?;
        }
        let Some(resp) = lyric_resp else {
            return Ok(None);
        };
        let orig_raw = resp.lrc.map(|l| l.lyric).unwrap_or_default();
        if orig_raw.trim().is_empty() {
            return Ok(None);
        }
        let trans_raw = resp
            .tlyric
            .map(|t| t.lyric)
            .filter(|t| !t.trim().is_empty());
        let parsed = parser::merge_bilingual(&orig_raw, trans_raw.as_deref());
        let id_str = song.song_id.to_string();
        let validated = validate_provider_candidate(
            "netease",
            query,
            &id_str,
            &song.title,
            song.duration_ms,
            parsed,
        );
        if let Some(ref ok) = validated {
            tracing::debug!(
                song_id = song.song_id,
                lines = ok.lines.len(),
                has_translation = ok.has_translation(),
                "[lyrics/netease] parsed"
            );
        }
        Ok(validated)
    }

    async fn post_weapi<T: DeserializeOwned>(
        &self,
        url: &str,
        body: Value,
        tag: &str,
    ) -> Result<Option<(reqwest::StatusCode, T)>, LyricsError> {
        let payload = encrypt_weapi(&body.to_string());
        let req = self
            .client
            .post(url)
            .header("Referer", NETEASE_REFERER)
            .header("Cookie", NETEASE_COOKIE)
            .form(&[
                ("params", payload.params.as_str()),
                ("encSecKey", payload.enc_sec_key),
            ]);
        send_json(req, tag).await
    }

    async fn search_with_keyword(
        &self,
        query: &TrackQuery,
        keyword: &str,
    ) -> Result<Vec<NetEaseMatch>, LyricsError> {
        match self.search_weapi(query, keyword).await {
            Ok(hits) if !hits.is_empty() => return Ok(hits),
            Ok(_) => {}
            Err(err) => tracing::debug!(
                keyword,
                ?err,
                "[lyrics/netease] weapi search error, trying REST"
            ),
        }
        self.search_api(query, keyword).await
    }

    async fn search_weapi(
        &self,
        query: &TrackQuery,
        keyword: &str,
    ) -> Result<Vec<NetEaseMatch>, LyricsError> {
        let body =
            json!({ "csrf_token": "", "s": keyword, "type": "1", "limit": "10", "offset": "0" });
        let url = "https://music.163.com/weapi/cloudsearch/get/web";
        let Some((status, body)) = self
            .post_weapi::<SearchResponse>(url, body, "search")
            .await?
        else {
            return Ok(Vec::new());
        };
        let code = body.code.unwrap_or(-1);
        let abroad = body.abroad;
        let songs = body.result.songs;
        tracing::debug!(%status, code, abroad, candidates = songs.len(), "[lyrics/netease] weapi search");
        if code != 200 || abroad {
            return Ok(Vec::new());
        }
        Ok(rank_netease_songs(query, songs))
    }

    async fn search_api(
        &self,
        query: &TrackQuery,
        keyword: &str,
    ) -> Result<Vec<NetEaseMatch>, LyricsError> {
        let req = self
            .client
            .post("https://music.163.com/api/search/get/web")
            .header("Referer", NETEASE_REFERER)
            .header("Cookie", NETEASE_COOKIE)
            .query(&[
                ("s", keyword),
                ("type", "1"),
                ("limit", "10"),
                ("offset", "0"),
            ]);
        let Some((status, body)) = send_json::<SearchResponse>(req, "netease/rest_search").await?
        else {
            return Ok(Vec::new());
        };
        let code = body.code.unwrap_or(-1);
        let songs = body.result.songs;
        tracing::debug!(%status, code, candidates = songs.len(), "[lyrics/netease] REST search");
        if code != 200 {
            return Ok(Vec::new());
        }
        Ok(rank_netease_songs(query, songs))
    }

    async fn fetch_lyric_weapi(&self, song_id: u64) -> Result<Option<LyricResponse>, LyricsError> {
        let body = json!({
            "id": song_id.to_string(),
            "os": "pc", "lv": "-1", "kv": "-1", "tv": "-1", "rv": "-1", "csrf_token": "",
        });
        let url = "https://music.163.com/weapi/song/lyric?csrf_token=";
        let Some((status, parsed)) = self.post_weapi::<LyricResponse>(url, body, "lyric").await?
        else {
            return Ok(None);
        };
        tracing::debug!(%status, song_id, code = parsed.code, "[lyrics/netease] weapi lyric");
        Ok((parsed.code == 200).then_some(parsed))
    }

    async fn fetch_lyric_api(&self, song_id: u64) -> Result<Option<LyricResponse>, LyricsError> {
        let id_str = song_id.to_string();
        let req = self
            .client
            .get("https://music.163.com/api/song/lyric")
            .header("Referer", NETEASE_REFERER)
            .header("Cookie", NETEASE_COOKIE)
            .query(&[("id", id_str.as_str()), ("lv", "-1"), ("tv", "-1")]);
        let Some((status, parsed)) = send_json::<LyricResponse>(req, "netease/rest_lyric").await?
        else {
            return Ok(None);
        };
        tracing::debug!(%status, song_id, code = parsed.code, "[lyrics/netease] REST lyric");
        Ok((parsed.code == 200).then_some(parsed))
    }
}

impl LyricProvider for NetEaseProvider {
    fn name(&self) -> &'static str {
        "netease"
    }

    fn fetch<'a>(&'a self, query: &'a TrackQuery) -> LyricFuture<'a> {
        Box::pin(self.fetch_inner(query))
    }
}

fn rank_netease_songs(query: &TrackQuery, songs: Vec<SearchSong>) -> Vec<NetEaseMatch> {
    let preview: Vec<String> = songs
        .iter()
        .take(3)
        .map(|s| format!("{}({}ms)", s.name, if s.dt > 0 { s.dt } else { s.duration }))
        .collect();
    let prepared = PreparedQuery::new(query);
    let ranked: Vec<(i32, NetEaseMatch)> = songs
        .into_iter()
        .filter_map(|song| {
            let artists_vec = if !song.ar.is_empty() {
                &song.ar
            } else {
                &song.artists
            };
            let artists: Vec<&str> = artists_vec.iter().map(|a| a.name.as_str()).collect();
            let dur_ms = if song.dt > 0 { song.dt } else { song.duration };
            let score =
                prepared.score_candidate(&song.name, &artists, (dur_ms > 0).then_some(dur_ms))?;
            Some((
                score,
                NetEaseMatch {
                    song_id: song.id,
                    title: song.name,
                    duration_ms: dur_ms,
                },
            ))
        })
        .collect();
    finalize_ranked("netease", &preview, ranked)
}
