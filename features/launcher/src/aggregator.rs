use crate::model::{ResultKind, SearchResult, SearchTab};

/// Total display budget for the `All` tab (`5 + 8 + 4 + 2 = 19`).
pub const ALL_TOTAL_BUDGET: usize = 19;

/// Base guaranteed per-category quotas in the `All` tab (unused slots dynamically backfill).
pub const ALL_QUOTA_APPS: usize = 5;
pub const ALL_QUOTA_FILES: usize = 8;
pub const ALL_QUOTA_CLIPBOARD: usize = 4;
pub const ALL_QUOTA_SYSTEM: usize = 2;

/// Single-category tab limits (`Files` paginates in chunks of `TAB_LIMIT_FILES`).
pub const TAB_LIMIT_FILES: usize = 60;
pub const TAB_LIMIT_DEFAULT: usize = 50;

/// Raw ranked result buckets gathered from each launcher data source.
#[derive(Debug, Default)]
pub struct SourceBuckets<'a> {
    pub apps: &'a [SearchResult],
    pub files: &'a [SearchResult],
    pub clipboard: &'a [SearchResult],
    pub system: &'a [SearchResult],
    pub file_total: Option<usize>,
}

/// Displayed vs. total count summary for a single result group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupCount {
    pub kind: ResultKind,
    pub shown: usize,
    pub total: usize,
}

impl GroupCount {
    /// Returns `true` when additional items exist beyond those currently displayed.
    pub const fn is_truncated(self) -> bool {
        self.total > self.shown
    }
}

/// Aggregated result slice together with per-group display counts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AggregatedView {
    pub items: Vec<SearchResult>,
    pub groups: Vec<GroupCount>,
}

/// Computes per-category allocations for the `All` tab with round-robin dynamic backfill.
fn compute_all_allocations(avail: [usize; 4]) -> [usize; 4] {
    const BASE: [usize; 4] = [
        ALL_QUOTA_APPS,
        ALL_QUOTA_FILES,
        ALL_QUOTA_CLIPBOARD,
        ALL_QUOTA_SYSTEM,
    ];
    let mut take = [
        avail[0].min(BASE[0]),
        avail[1].min(BASE[1]),
        avail[2].min(BASE[2]),
        avail[3].min(BASE[3]),
    ];
    let used: usize = take.iter().sum();
    let mut spare = ALL_TOTAL_BUDGET.saturating_sub(used);

    while spare > 0 {
        let mut progressed = false;
        for i in 0..4 {
            if spare == 0 {
                break;
            }
            if take[i] < avail[i] {
                take[i] += 1;
                spare -= 1;
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    take
}

/// Merges per-source results under the active [`SearchTab`] and returns truncation metadata.
pub fn aggregate_with_counts(tab: SearchTab, buckets: SourceBuckets<'_>) -> AggregatedView {
    let file_total = buckets
        .file_total
        .unwrap_or(buckets.files.len())
        .max(buckets.files.len());

    match tab {
        SearchTab::All => {
            let alloc = compute_all_allocations([
                buckets.apps.len(),
                buckets.files.len(),
                buckets.clipboard.len(),
                buckets.system.len(),
            ]);
            let sources = [
                (ResultKind::App, buckets.apps, buckets.apps.len(), alloc[0]),
                (ResultKind::File, buckets.files, file_total, alloc[1]),
                (
                    ResultKind::Clipboard,
                    buckets.clipboard,
                    buckets.clipboard.len(),
                    alloc[2],
                ),
                (
                    ResultKind::System,
                    buckets.system,
                    buckets.system.len(),
                    alloc[3],
                ),
            ];
            let mut items = Vec::with_capacity(ALL_TOTAL_BUDGET);
            let mut groups = Vec::with_capacity(4);
            for (kind, slice, total, take_n) in sources {
                if take_n == 0 {
                    continue;
                }
                items.extend(slice.iter().take(take_n).cloned());
                groups.push(GroupCount {
                    kind,
                    shown: take_n,
                    total,
                });
            }
            AggregatedView { items, groups }
        }
        SearchTab::Apps => single_limited(ResultKind::App, buckets.apps, TAB_LIMIT_DEFAULT),
        SearchTab::Files => {
            let shown = buckets.files.len();
            let groups = if shown > 0 {
                vec![GroupCount {
                    kind: ResultKind::File,
                    shown,
                    total: file_total,
                }]
            } else {
                Vec::new()
            };
            AggregatedView {
                items: buckets.files.to_vec(),
                groups,
            }
        }
        SearchTab::Clipboard => {
            single_limited(ResultKind::Clipboard, buckets.clipboard, TAB_LIMIT_DEFAULT)
        }
        SearchTab::System => single_limited(ResultKind::System, buckets.system, TAB_LIMIT_DEFAULT),
    }
}

fn single_limited(kind: ResultKind, slice: &[SearchResult], limit: usize) -> AggregatedView {
    let items: Vec<SearchResult> = slice.iter().take(limit).cloned().collect();
    let groups = if items.is_empty() {
        Vec::new()
    } else {
        vec![GroupCount {
            kind,
            shown: items.len(),
            total: slice.len(),
        }]
    };
    AggregatedView { items, groups }
}

/// Merges per-source results according to the active [`SearchTab`] quotas and order.
pub fn aggregate_results(tab: SearchTab, buckets: SourceBuckets<'_>) -> Vec<SearchResult> {
    aggregate_with_counts(tab, buckets).items
}

#[cfg(test)]
#[path = "../../../tests/launcher/aggregator_tests.rs"]
mod tests;
