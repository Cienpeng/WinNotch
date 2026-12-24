use super::*;
use launcher::{ActionKind, ResultMeta, SystemCommand};

fn dummy(kind: ResultKind) -> SearchResult {
    SearchResult {
        id: "x".to_owned(),
        kind,
        action: ActionKind::RunSystem(SystemCommand::LockScreen),
        title: String::new(),
        subtitle: String::new(),
        path: None,
        score: 0,
        meta: ResultMeta::default(),
    }
}

#[test]
fn maps_logical_to_visual_index_with_group_headings() {
    assert_eq!(logical_to_visual_index(SearchTab::All, &[], 0), 0);

    let items = vec![
        dummy(ResultKind::App),
        dummy(ResultKind::App),
        dummy(ResultKind::File),
        dummy(ResultKind::File),
        dummy(ResultKind::System),
    ];
    // Visual order: [H:App, A0, A1, H:File, F0, F1, H:Sys, S0]
    assert_eq!(logical_to_visual_index(SearchTab::All, &items, 0), 1);
    assert_eq!(logical_to_visual_index(SearchTab::All, &items, 1), 2);
    assert_eq!(logical_to_visual_index(SearchTab::All, &items, 2), 4);
    assert_eq!(logical_to_visual_index(SearchTab::All, &items, 3), 5);
    assert_eq!(logical_to_visual_index(SearchTab::All, &items, 4), 7);

    // Single-category tabs have no group headings.
    assert_eq!(logical_to_visual_index(SearchTab::Files, &items, 0), 0);
    assert_eq!(logical_to_visual_index(SearchTab::Files, &items, 4), 4);
}
