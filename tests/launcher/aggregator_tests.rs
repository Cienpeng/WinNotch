use super::*;
use crate::model::{ActionKind, ResultMeta, SystemCommand};

fn dummy(id: &str, kind: ResultKind) -> SearchResult {
    SearchResult {
        id: id.to_owned(),
        kind,
        action: ActionKind::RunSystem(SystemCommand::LockScreen),
        title: id.to_owned(),
        subtitle: String::new(),
        path: None,
        score: 10,
        meta: ResultMeta::default(),
    }
}

fn make_many(prefix: &str, kind: ResultKind, count: usize) -> Vec<SearchResult> {
    (0..count)
        .map(|i| dummy(&format!("{prefix}:{i}"), kind))
        .collect()
}

#[test]
fn all_tab_enforces_base_quotas_when_all_sources_full() {
    let apps = make_many("app", ResultKind::App, 10);
    let files = make_many("file", ResultKind::File, 60);
    let clipboard = make_many("clip", ResultKind::Clipboard, 10);
    let system = make_many("sys", ResultKind::System, 7);

    let view = aggregate_with_counts(
        SearchTab::All,
        SourceBuckets {
            apps: &apps,
            files: &files,
            clipboard: &clipboard,
            system: &system,
            file_total: Some(124),
        },
    );
    assert_eq!(view.items.len(), ALL_TOTAL_BUDGET);
    assert_eq!(
        view.groups,
        vec![
            GroupCount {
                kind: ResultKind::App,
                shown: 5,
                total: 10,
            },
            GroupCount {
                kind: ResultKind::File,
                shown: 8,
                total: 124,
            },
            GroupCount {
                kind: ResultKind::Clipboard,
                shown: 4,
                total: 10,
            },
            GroupCount {
                kind: ResultKind::System,
                shown: 2,
                total: 7,
            },
        ]
    );
    assert!(view.groups[1].is_truncated());
    assert_eq!(view.items[0].kind, ResultKind::App);
    assert_eq!(view.items[5].kind, ResultKind::File);
    assert_eq!(view.items[13].kind, ResultKind::Clipboard);
    assert_eq!(view.items[17].kind, ResultKind::System);
}

#[test]
fn all_tab_backfills_files_when_other_sources_empty() {
    let files = make_many("file", ResultKind::File, 60);
    let view = aggregate_with_counts(
        SearchTab::All,
        SourceBuckets {
            files: &files,
            file_total: Some(240),
            ..Default::default()
        },
    );
    assert_eq!(view.items.len(), 19);
    assert_eq!(
        view.groups,
        vec![GroupCount {
            kind: ResultKind::File,
            shown: 19,
            total: 240,
        }]
    );
}

#[test]
fn all_tab_backfills_partial_and_balanced_overflows() {
    let one_app = make_many("app", ResultKind::App, 1);
    let files = make_many("file", ResultKind::File, 60);
    let partial = aggregate_with_counts(
        SearchTab::All,
        SourceBuckets {
            apps: &one_app,
            files: &files,
            file_total: Some(60),
            ..Default::default()
        },
    );
    assert_eq!(partial.items.len(), 19);
    assert_eq!(partial.groups[0].shown, 1);
    assert_eq!(partial.groups[1].shown, 18);

    let many_apps = make_many("app", ResultKind::App, 10);
    let balanced = aggregate_with_counts(
        SearchTab::All,
        SourceBuckets {
            apps: &many_apps,
            files: &files,
            file_total: Some(60),
            ..Default::default()
        },
    );
    assert_eq!(balanced.items.len(), 19);
    assert_eq!(balanced.groups[0].shown, 8);
    assert_eq!(balanced.groups[1].shown, 11);
}

#[test]
fn single_tabs_relax_limits_and_preserve_paginated_files() {
    let apps = make_many("app", ResultKind::App, 65);
    let files = make_many("file", ResultKind::File, 120);
    let clipboard = make_many("clip", ResultKind::Clipboard, 65);
    let system = make_many("sys", ResultKind::System, 65);

    let apps_view = aggregate_with_counts(
        SearchTab::Apps,
        SourceBuckets {
            apps: &apps,
            ..Default::default()
        },
    );
    assert_eq!(apps_view.items.len(), 50);
    assert_eq!(apps_view.groups[0].total, 65);

    let clip_view = aggregate_with_counts(
        SearchTab::Clipboard,
        SourceBuckets {
            clipboard: &clipboard,
            ..Default::default()
        },
    );
    assert_eq!(clip_view.items.len(), 50);

    let sys_view = aggregate_with_counts(
        SearchTab::System,
        SourceBuckets {
            system: &system,
            ..Default::default()
        },
    );
    assert_eq!(sys_view.items.len(), 50);

    let files_view = aggregate_with_counts(
        SearchTab::Files,
        SourceBuckets {
            files: &files,
            file_total: Some(300),
            ..Default::default()
        },
    );
    assert_eq!(files_view.items.len(), 120);
    assert_eq!(
        files_view.groups,
        vec![GroupCount {
            kind: ResultKind::File,
            shown: 120,
            total: 300,
        }]
    );
}
