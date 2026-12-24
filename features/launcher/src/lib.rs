mod aggregator;
mod apps;
mod calc;
mod error;
mod model;
mod service;
mod system;

pub use aggregator::{
    ALL_QUOTA_APPS, ALL_QUOTA_CLIPBOARD, ALL_QUOTA_FILES, ALL_QUOTA_SYSTEM, ALL_TOTAL_BUDGET,
    AggregatedView, GroupCount, SourceBuckets, TAB_LIMIT_DEFAULT, TAB_LIMIT_FILES,
    aggregate_results, aggregate_with_counts,
};
pub use calc::{evaluate_expression, format_calc_value};
pub use error::LauncherError;
pub use model::{
    ActionKind, AppEntry, CalcResult, ResultKind, ResultMeta, SearchResult, SearchTab,
    SystemCommand,
};
pub use service::LauncherService;
