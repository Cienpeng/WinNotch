mod classifier;
mod error;
mod hash;
mod model;
mod store;
mod store_sql;
#[cfg(test)]
#[path = "../../../tests/clipboard/store_tests.rs"]
mod store_tests;

pub use classifier::{Classification, classify_text, parse_color_rgba};
pub use error::ClipboardError;
pub use hash::sha256_hex;
pub use model::{
    ClipboardItem, ClipboardQuery, ContentKind, NewClipboardItem, format_relative_time,
};
pub use store::{ClipboardService, DEFAULT_MAX_HISTORY_ITEMS};
