use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{ClipboardQuery, ClipboardService, ContentKind, NewClipboardItem};

fn make_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("win_notch_cb_{tag}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn deduplicates_bumps_timestamp_and_preserves_pin() {
    let dir = make_temp_dir("dedup");
    let service = ClipboardService::open_in_memory(&dir).expect("open store");

    let first = service
        .upsert(NewClipboardItem::Text {
            text: "#ff3366".to_owned(),
            source_app: Some("Figma".to_owned()),
        })
        .expect("upsert color");
    assert_eq!(first.kind, ContentKind::Color);
    assert_eq!(first.color_rgba, Some([0xff, 0x33, 0x66, 0xff]));
    assert!(service.toggle_pin(first.id).expect("pin item"));

    let second = service
        .upsert(NewClipboardItem::Text {
            text: "https://rust-lang.org".to_owned(),
            source_app: Some("Edge".to_owned()),
        })
        .expect("upsert link");
    assert_eq!(second.kind, ContentKind::Link);

    let bumped = service
        .upsert(NewClipboardItem::Text {
            text: "#ff3366".to_owned(),
            source_app: None,
        })
        .expect("duplicate upsert");
    assert_eq!(bumped.id, first.id);
    assert!(bumped.pinned);
    assert!(bumped.updated_at_ms > first.updated_at_ms);
    assert_eq!(bumped.source_app.as_deref(), Some("Figma"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn fts5_trigram_and_short_cjk_like_fallback_search_work() {
    let dir = make_temp_dir("search");
    let service = ClipboardService::open_in_memory(&dir).expect("open store");

    service
        .upsert(NewClipboardItem::Text {
            text: "红苹果与语义剪贴板测试功能".to_owned(),
            source_app: Some("WeChat".to_owned()),
        })
        .expect("insert cjk text");
    service
        .upsert(NewClipboardItem::Text {
            text: "fn compute_hash(data: &[u8]) -> String".to_owned(),
            source_app: Some("VS Code".to_owned()),
        })
        .expect("insert code");
    service
        .upsert(NewClipboardItem::Text {
            text: "#10b981".to_owned(),
            source_app: Some("Figma".to_owned()),
        })
        .expect("insert color");

    // 1-char CJK fallback
    let single_cjk = service
        .search(&ClipboardQuery::new().with_keyword("红"))
        .expect("single cjk search");
    assert_eq!(single_cjk.len(), 1);
    assert!(
        single_cjk[0]
            .text_content
            .as_deref()
            .unwrap_or("")
            .contains("红苹果")
    );

    // 2-char CJK & ASCII fallback
    let two_char_cjk = service
        .search(&ClipboardQuery::new().with_keyword("语义"))
        .expect("two-char cjk search");
    assert_eq!(two_char_cjk.len(), 1);
    let two_char_ascii = service
        .search(&ClipboardQuery::new().with_keyword("fn"))
        .expect("two-char ascii search");
    assert_eq!(two_char_ascii.len(), 1);
    assert_eq!(two_char_ascii[0].kind, ContentKind::Code);

    // >= 3-char CJK & ASCII FTS5 trigram
    let fts_cjk = service
        .search(&ClipboardQuery::new().with_keyword("测试功能"))
        .expect("fts trigram cjk search");
    assert_eq!(fts_cjk.len(), 1);
    let fts_ascii = service
        .search(&ClipboardQuery::new().with_keyword("compute_hash"))
        .expect("fts trigram ascii search");
    assert_eq!(fts_ascii.len(), 1);
    let fts_hex = service
        .search(&ClipboardQuery::new().with_keyword("#10b981"))
        .expect("fts trigram hex punctuation search");
    assert_eq!(fts_hex.len(), 1);

    // Kind & pinned filters
    let colors = service
        .search(&ClipboardQuery::new().with_kind(Some(ContentKind::Color)))
        .expect("kind filter");
    assert_eq!(colors.len(), 1);
    service.toggle_pin(colors[0].id).expect("pin color");
    let pinned = service
        .search(&ClipboardQuery::new().with_pinned_only(true))
        .expect("pinned filter");
    assert_eq!(pinned.len(), 1);
    assert_eq!(pinned[0].id, colors[0].id);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn capacity_pruning_delete_and_clear_remove_orphan_png_files() {
    let dir = make_temp_dir("prune");
    let service = ClipboardService::open_in_memory_with_capacity(&dir, 3).expect("open store");

    let img_pinned = service
        .upsert(NewClipboardItem::Image {
            png_bytes: vec![0x89, b'P', b'N', b'G', 1, 2, 3],
            width: 10,
            height: 10,
            source_app: Some("Snip".to_owned()),
        })
        .expect("upsert pinned img");
    service.toggle_pin(img_pinned.id).expect("pin image");

    let img_old = service
        .upsert(NewClipboardItem::Image {
            png_bytes: vec![0x89, b'P', b'N', b'G', 4, 5, 6],
            width: 20,
            height: 20,
            source_app: Some("Snip".to_owned()),
        })
        .expect("upsert old unpinned img");

    let _t1 = service
        .upsert(NewClipboardItem::Text {
            text: "alpha".to_owned(),
            source_app: None,
        })
        .expect("upsert alpha");
    // 4th item triggers prune of oldest unpinned (img_old), keeping pinned img_pinned intact.
    let t2 = service
        .upsert(NewClipboardItem::Text {
            text: "beta".to_owned(),
            source_app: None,
        })
        .expect("upsert beta");

    let all = service.search(&ClipboardQuery::new()).expect("list all");
    assert_eq!(all.len(), 3);
    assert!(all.iter().any(|item| item.id == img_pinned.id));
    assert!(!all.iter().any(|item| item.id == img_old.id));
    assert!(img_pinned.image_path.as_ref().expect("path").exists());
    assert!(!img_old.image_path.as_ref().expect("path").exists());

    // Clear unpinned leaves pinned image untouched on disk & DB
    let cleared = service.clear_unpinned().expect("clear unpinned");
    assert_eq!(cleared, 2);
    assert!(
        service
            .search(&ClipboardQuery::new())
            .expect("after clear")
            .len()
            == 1
    );
    assert!(img_pinned.image_path.as_ref().expect("path").exists());
    assert!(!service.delete(t2.id).expect("already cleared"));

    // Deleting pinned item cleans up its PNG file
    assert!(service.delete(img_pinned.id).expect("delete pinned"));
    assert!(!img_pinned.image_path.as_ref().expect("path").exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn set_limits_prunes_excess_items_and_image_bytes_immediately() {
    let dir = make_temp_dir("limits");
    let service = ClipboardService::open_in_memory_with_capacity(&dir, 10).expect("open store");

    let img_old = service
        .upsert(NewClipboardItem::Image {
            png_bytes: vec![1u8; 64],
            width: 10,
            height: 10,
            source_app: None,
        })
        .expect("old img");
    let img_new = service
        .upsert(NewClipboardItem::Image {
            png_bytes: vec![2u8; 64],
            width: 10,
            height: 10,
            source_app: None,
        })
        .expect("new img");
    service
        .upsert(NewClipboardItem::Text {
            text: "keep-me-newest".to_owned(),
            source_app: None,
        })
        .expect("text");

    let pruned = service.set_limits(3, 80).expect("shrink image budget");
    assert_eq!(pruned, 1);
    assert!(!img_old.image_path.as_ref().expect("old path").exists());
    assert!(img_new.image_path.as_ref().expect("new path").exists());

    let pruned_items = service.set_limits(1, 1024).expect("shrink item cap");
    assert_eq!(pruned_items, 1);
    assert_eq!(service.count().expect("count"), 1);

    let _ = fs::remove_dir_all(&dir);
}
