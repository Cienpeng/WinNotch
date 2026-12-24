mod cache;
mod engine;
mod error;
mod model;
pub mod parser;
pub mod providers;
mod validate;
mod worker;

pub use cache::{LyricCache, MAX_CACHED_LYRICS};
pub use engine::LyricEngine;
pub use error::LyricsError;
pub use model::{LyricLine, SyncedLyrics, TrackQuery};
pub use validate::{
    LyricRejectReason, MAX_DURATION_DIFF_MS, MIN_VALID_LYRIC_LINES, is_latin_dominant_query,
    is_likely_non_chinese_lyrics, sanitize_and_validate,
};
pub use worker::{LyricController, TrackLyricsState, start_lyric_service};
