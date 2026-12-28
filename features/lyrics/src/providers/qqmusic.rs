use serde::Deserialize;
use serde_json::json;

use crate::{LyricsError, SyncedLyrics, TrackQuery, parser};

use super::qq_crypto::{decode_base64_lyric, decode_qrc_stream, extract_xml_tag_text};
use super::{
    LyricFuture, LyricProvider, MAX_HTTP_BODY_BYTES, PreparedQuery, build_http_client,
    finalize_ranked, provider_err, read_response_bytes_bounded, send_json, try_ranked_keywords,
    validate_provider_candidate,
};

const QQ_REFERER: &str = "https://y.qq.com/";

struct QqSongMatch {
    song_id: String,
    song_mid: String,
    title: String,
    duration_ms: u64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct QqSinger {
    name: String,
}

#[derive(Default, Deserialize)]
#[serde(untagged)]
enum QqIdField {
    Text(String),
    Number(u64),
    #[default]
    Missing,
}

impl QqIdField {
    fn into_non_empty(self) -> Option<String> {
        match self {
            Self::Text(s) => {
                let t = s.trim();
                (!t.is_empty()).then(|| t.to_owned())
            }
            Self::Number(n) => Some(n.to_string()),
            Self::Missing => None,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct QqSongItem {
    id: QqIdField,
    songid: QqIdField,
    mid: String,
    songmid: String,
    name: String,
    title: String,
    songname: String,
    interval: u64,
    singer: Vec<QqSinger>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct QqSongContainer {
    list: Vec<QqSongItem>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct QqMusicuBody {
    song: QqSongContainer,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct QqMusicuData {
    code: Option<i64>,
    body: QqMusicuBody,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct QqMusicuReq1 {
    code: Option<i64>,
    data: QqMusicuData,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct QqMusicuResponse {
    code: Option<i64>,
    req_1: QqMusicuReq1,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct QqClientCpData {
    song: QqSongContainer,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct QqClientCpResponse {
    code: Option<i64>,
    data: QqClientCpData,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct QqBase64LyricResponse {
    code: Option<i64>,
    lyric: String,
    trans: String,
}

/// QQ Music desktop search + QRC / Base64 LRC bilingual lyric provider.
pub struct QqMusicProvider {
    client: reqwest::Client,
}

impl QqMusicProvider {
    /// Creates a [`QqMusicProvider`] sharing a pooled HTTPS client.
    pub fn with_client(client: reqwest::Client) -> Self {
        Self { client }
    }

    /// Creates a [`QqMusicProvider`] with its own pooled HTTPS client.
    pub fn new() -> Result<Self, LyricsError> {
        Ok(Self::with_client(build_http_client()?))
    }

    async fn fetch_inner(&self, query: &TrackQuery) -> Result<Option<SyncedLyrics>, LyricsError> {
        if query.title.trim().is_empty() {
            return Ok(None);
        }
        try_ranked_keywords(
            "qqmusic",
            query,
            |s: &QqSongMatch| {
                if !s.song_id.is_empty() {
                    s.song_id.clone()
                } else {
                    s.song_mid.clone()
                }
            },
            |kw| async move { self.search_with_keyword(query, &kw).await },
            |song| async move { self.fetch_and_validate_candidate(query, &song).await },
        )
        .await
    }

    async fn fetch_and_validate_candidate(
        &self,
        query: &TrackQuery,
        picked: &QqSongMatch,
    ) -> Result<Option<SyncedLyrics>, LyricsError> {
        let mut merged = if !picked.song_id.is_empty() {
            match self.fetch_qrc_lyrics(&picked.song_id).await {
                Ok(found) => {
                    found.map(|(orig, trans)| parser::merge_bilingual(&orig, trans.as_deref()))
                }
                Err(err) => {
                    tracing::debug!(
                        song_id = %picked.song_id,
                        ?err,
                        "[lyrics/qqmusic] QRC download error, trying base64 fallback"
                    );
                    None
                }
            }
        } else {
            None
        };
        if merged.as_ref().is_none_or(|m| m.lines.is_empty())
            && !picked.song_mid.is_empty()
            && let Some((orig, trans)) = self.fetch_base64_lyrics(&picked.song_mid).await?
        {
            merged = Some(parser::merge_bilingual(&orig, trans.as_deref()));
        }
        let Some(parsed) = merged else {
            return Ok(None);
        };
        Ok(validate_provider_candidate(
            "qqmusic",
            query,
            &picked.song_id,
            &picked.title,
            picked.duration_ms,
            parsed,
        ))
    }

    async fn search_with_keyword(
        &self,
        query: &TrackQuery,
        keyword: &str,
    ) -> Result<Vec<QqSongMatch>, LyricsError> {
        match self.search_musicu(query, keyword).await {
            Ok(hits) if !hits.is_empty() => return Ok(hits),
            Ok(_) => {}
            Err(err) => {
                tracing::debug!(
                    keyword,
                    ?err,
                    "[lyrics/qqmusic] musicu search error, trying client_search_cp"
                );
            }
        }
        self.search_client_cp(query, keyword).await
    }

    async fn search_musicu(
        &self,
        query: &TrackQuery,
        keyword: &str,
    ) -> Result<Vec<QqSongMatch>, LyricsError> {
        let payload = json!({
            "comm": { "ct": 20, "cv": 1859, "uin": "0", "format": "json", "platform": "yqq" },
            "req_1": {
                "method": "DoSearchForQQMusicDesktop",
                "module": "music.search.SearchCgiService",
                "param": { "num_per_page": "10", "page_num": "1", "query": keyword, "search_type": 0 }
            }
        });
        let req = self
            .client
            .post("https://u.y.qq.com/cgi-bin/musicu.fcg")
            .header("Referer", QQ_REFERER)
            .json(&payload);
        let Some((status, body)) = send_json::<QqMusicuResponse>(req, "qqmusic/musicu").await?
        else {
            return Ok(Vec::new());
        };
        let code = body.code.unwrap_or(-1);
        let req1_code = body.req_1.code.unwrap_or(-1);
        let data_code = body.req_1.data.code.unwrap_or(-1);
        let songs = body.req_1.data.body.song.list;
        tracing::debug!(%status, code, req1_code, data_code, candidates = songs.len(), "[lyrics/qqmusic] musicu");
        if code != 0 || req1_code != 0 || data_code != 0 {
            return Ok(Vec::new());
        }
        Ok(rank_qq_songs(query, songs))
    }

    async fn search_client_cp(
        &self,
        query: &TrackQuery,
        keyword: &str,
    ) -> Result<Vec<QqSongMatch>, LyricsError> {
        let req = self
            .client
            .get("https://c.y.qq.com/soso/fcgi-bin/client_search_cp")
            .header("Referer", QQ_REFERER)
            .query(&[("w", keyword), ("format", "json"), ("p", "1"), ("n", "10")]);
        let Some((status, body)) =
            send_json::<QqClientCpResponse>(req, "qqmusic/client_search_cp").await?
        else {
            return Ok(Vec::new());
        };
        let code = body.code.unwrap_or(-1);
        let songs = body.data.song.list;
        tracing::debug!(%status, code, candidates = songs.len(), "[lyrics/qqmusic] client_search_cp");
        if code != 0 {
            return Ok(Vec::new());
        }
        Ok(rank_qq_songs(query, songs))
    }

    async fn fetch_qrc_lyrics(
        &self,
        song_id: &str,
    ) -> Result<Option<(String, Option<String>)>, LyricsError> {
        let resp = self
            .client
            .post("https://c.y.qq.com/qqmusic/fcgi-bin/lyric_download.fcg")
            .header("Referer", QQ_REFERER)
            .form(&[
                ("version", "15"),
                ("miniversion", "82"),
                ("lrctype", "4"),
                ("musicid", song_id),
            ])
            .send()
            .await
            .map_err(provider_err)?;
        let status = resp.status();
        if !status.is_success() {
            tracing::debug!(%status, song_id, "[lyrics/qqmusic] QRC download failed");
            return Ok(None);
        }
        let bytes = read_response_bytes_bounded(resp, MAX_HTTP_BODY_BYTES).await?;
        let raw = String::from_utf8_lossy(&bytes);
        let cleaned_xml = raw.replace("<!--", "").replace("-->", "");
        let orig = extract_xml_tag_text(&cleaned_xml, "content").and_then(decode_qrc_stream);
        let trans = extract_xml_tag_text(&cleaned_xml, "contentts")
            .and_then(decode_qrc_stream)
            .filter(|s| !s.trim().is_empty());
        tracing::debug!(%status, song_id, has_orig = orig.is_some(), has_trans = trans.is_some(), "[lyrics/qqmusic] QRC download");
        Ok(orig.filter(|s| !s.trim().is_empty()).map(|o| (o, trans)))
    }

    async fn fetch_base64_lyrics(
        &self,
        song_mid: &str,
    ) -> Result<Option<(String, Option<String>)>, LyricsError> {
        let req = self
            .client
            .get("https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg")
            .header("Referer", QQ_REFERER)
            .query(&[
                ("songmid", song_mid),
                ("format", "json"),
                ("g_tk", "5381"),
                ("nobase64", "0"),
            ]);
        let Some((status, body)) =
            send_json::<QqBase64LyricResponse>(req, "qqmusic/base64").await?
        else {
            return Ok(None);
        };
        let code = body.code.unwrap_or(-1);
        let orig = decode_base64_lyric(&body.lyric);
        let trans = decode_base64_lyric(&body.trans);
        tracing::debug!(%status, song_mid, code, has_orig = orig.is_some(), has_trans = trans.is_some(), "[lyrics/qqmusic] base64 lyric");
        Ok((code == 0).then(|| orig.map(|o| (o, trans))).flatten())
    }
}

impl LyricProvider for QqMusicProvider {
    fn name(&self) -> &'static str {
        "qqmusic"
    }

    fn fetch<'a>(&'a self, query: &'a TrackQuery) -> LyricFuture<'a> {
        Box::pin(self.fetch_inner(query))
    }
}

fn rank_qq_songs(query: &TrackQuery, songs: Vec<QqSongItem>) -> Vec<QqSongMatch> {
    let preview: Vec<String> = songs
        .iter()
        .take(3)
        .map(|s| format!("{}({}s)", first_non_empty_title(s), s.interval))
        .collect();
    let prepared = PreparedQuery::new(query);
    let ranked: Vec<(i32, QqSongMatch)> = songs
        .into_iter()
        .filter_map(|song| {
            let title = first_non_empty_title(&song).to_owned();
            let song_id = song
                .id
                .into_non_empty()
                .or_else(|| song.songid.into_non_empty())
                .unwrap_or_default();
            let song_mid = [song.mid.trim(), song.songmid.trim()]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or_default()
                .to_owned();
            if (song_id.is_empty() && song_mid.is_empty()) || title.is_empty() {
                return None;
            }
            let artists: Vec<&str> = song.singer.iter().map(|s| s.name.as_str()).collect();
            let dur_ms = (song.interval > 0).then_some(song.interval.saturating_mul(1_000));
            let score = prepared.score_candidate(&title, &artists, dur_ms)?;
            Some((
                score,
                QqSongMatch {
                    song_id,
                    song_mid,
                    title,
                    duration_ms: dur_ms.unwrap_or(0),
                },
            ))
        })
        .collect();
    finalize_ranked("qqmusic", &preview, ranked)
}

fn first_non_empty_title(s: &QqSongItem) -> &str {
    [s.title.as_str(), s.songname.as_str(), s.name.as_str()]
        .into_iter()
        .find(|t| !t.trim().is_empty())
        .unwrap_or("")
}
