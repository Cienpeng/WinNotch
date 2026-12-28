use std::sync::{Arc, Mutex, RwLock};

use nucleo_matcher::{Config, Matcher};

use crate::aggregator::{AggregatedView, SourceBuckets, aggregate_results, aggregate_with_counts};
use crate::apps::{match_apps_with_matcher, scan_start_menu_apps};
use crate::calc::evaluate_expression;
use crate::error::LauncherError;
use crate::model::{AppEntry, CalcResult, SearchResult, SearchTab};
use crate::system::match_system_commands_with_matcher;

/// Thread-safe launcher service owning the cached Start Menu application index and reusable matcher.
#[derive(Clone)]
pub struct LauncherService {
    apps: Arc<RwLock<Vec<AppEntry>>>,
    matcher: Arc<Mutex<Matcher>>,
}

impl Default for LauncherService {
    fn default() -> Self {
        Self {
            apps: Arc::new(RwLock::new(Vec::new())),
            matcher: Arc::new(Mutex::new(Matcher::new(Config::DEFAULT))),
        }
    }
}

impl LauncherService {
    /// Creates an empty [`LauncherService`]; call [`Self::refresh_app_index`] on a background thread.
    pub fn new() -> Self {
        Self::default()
    }

    /// Rescans Start Menu directories and atomically swaps the in-memory app cache.
    pub fn refresh_app_index(&self) -> Result<usize, LauncherError> {
        let scanned = scan_start_menu_apps();
        let count = scanned.len();
        let mut guard = self
            .apps
            .write()
            .map_err(|_| LauncherError::IndexPoisoned)?;
        *guard = scanned;
        Ok(count)
    }

    /// Returns the number of cached applications currently indexed.
    pub fn app_count(&self) -> usize {
        self.apps.read().map_or(0, |guard| guard.len())
    }

    /// Evaluates a math expression if the input looks like a calculation.
    pub fn evaluate_calc(&self, query: &str) -> Option<CalcResult> {
        evaluate_expression(query)
    }

    /// Fuzzy-matches indexed Start Menu apps up to `limit` items reusing the internal `Matcher`.
    pub fn search_apps(&self, query: &str, limit: usize) -> Vec<SearchResult> {
        let Ok(guard) = self.apps.read() else {
            return Vec::new();
        };
        let Ok(mut matcher) = self.matcher.lock() else {
            return Vec::new();
        };
        match_apps_with_matcher(&guard, query, limit, &mut matcher)
    }

    /// Fuzzy-matches built-in system commands up to `limit` items reusing the internal `Matcher`.
    pub fn search_system(&self, query: &str, limit: usize) -> Vec<SearchResult> {
        let Ok(mut matcher) = self.matcher.lock() else {
            return Vec::new();
        };
        match_system_commands_with_matcher(query, limit, &mut matcher)
    }

    /// Aggregates multi-source buckets under the active [`SearchTab`] quotas.
    pub fn aggregate(&self, tab: SearchTab, buckets: SourceBuckets<'_>) -> Vec<SearchResult> {
        aggregate_results(tab, buckets)
    }

    /// Aggregates multi-source buckets and returns per-group displayed/total metadata.
    pub fn aggregate_with_counts(
        &self,
        tab: SearchTab,
        buckets: SourceBuckets<'_>,
    ) -> AggregatedView {
        aggregate_with_counts(tab, buckets)
    }
}
