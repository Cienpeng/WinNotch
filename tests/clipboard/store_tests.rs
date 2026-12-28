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

#[test]
fn set_limits_counts_text_only_pruning() {
    let dir = make_temp_dir("text_limits");
    let service = ClipboardService::open_in_memory_with_capacity(&dir, 10).expect("open store");

    for idx in 0..5 {
        service
            .upsert(NewClipboardItem::Text {
                text: format!("text-entry-{idx}"),
                source_app: None,
            })
            .expect("upsert text");
    }

    let pruned = service.set_limits(2, 1024 * 1024).expect("shrink text cap");
    assert_eq!(
        pruned, 3,
        "text-only eviction must report deleted row count"
    );
    assert_eq!(service.count().expect("count"), 2);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn atomic_png_write_recovers_corrupted_zero_byte_slot() {
    let dir = make_temp_dir("corrupt_png");
    let service = ClipboardService::open_in_memory(&dir).expect("open store");

    let payload = vec![0x89, b'P', b'N', b'G', 10, 20, 30, 40];
    let hash = crate::hash::hash_with_domain(b"img", &payload);
    let poisoned_path = dir.join(format!("{hash}.png"));
    fs::write(&poisoned_path, b"").expect("create 0-byte poisoned file");

    let saved = service
        .upsert(NewClipboardItem::Image {
            png_bytes: payload.clone(),
            width: 8,
            height: 8,
            source_app: None,
        })
        .expect("upsert recovers poisoned slot");
    let saved_path = saved.image_path.expect("image path");
    assert_eq!(fs::read(&saved_path).expect("read healed png"), payload);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn count_readonly_handles_special_uri_chars() {
    let dir = make_temp_dir("uri#1%20test");
    let db_path = dir.join("clipboard.db");
    let images_dir = dir.join("images");
    let service = ClipboardService::open(&db_path, &images_dir).expect("open disk store");
    service
        .upsert(NewClipboardItem::Text {
            text: "hello uri".to_owned(),
            source_app: None,
        })
        .expect("upsert");

    assert_eq!(
        ClipboardService::count_readonly(&db_path).expect("readonly count"),
        1
    );
    drop(service);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn migrates_v2_schema_and_backfills_image_size_bytes() {
    let dir = make_temp_dir("migrate_v2");
    let db_path = dir.join("clipboard.db");
    let images_dir = dir.join("images");
    fs::create_dir_all(&images_dir).expect("create images dir");
    let img1 = images_dir.join("legacy1.png");
    let img2 = images_dir.join("legacy2.png");
    fs::write(&img1, vec![7u8; 64]).expect("write legacy1");
    fs::write(&img2, vec![8u8; 64]).expect("write legacy2");

    {
        let conn = rusqlite::Connection::open(&db_path).expect("open v2 db");
        conn.execute_batch(
            "CREATE TABLE clipboard_items (
                id            INTEGER PRIMARY KEY AUTOINCREMENT,
                kind          TEXT NOT NULL,
                text_content  TEXT,
                image_path    TEXT,
                image_width   INTEGER,
                image_height  INTEGER,
                color_rgba    INTEGER,
                content_hash  TEXT NOT NULL UNIQUE,
                source_app    TEXT,
                pinned        INTEGER NOT NULL DEFAULT 0,
                updated_at_ms INTEGER NOT NULL
            );
            CREATE VIRTUAL TABLE clipboard_fts USING fts5(
                text_content,
                source_app,
                content='clipboard_items',
                content_rowid='id',
                tokenize='trigram'
            );
            CREATE TRIGGER clipboard_items_ai AFTER INSERT ON clipboard_items BEGIN
                INSERT INTO clipboard_fts(rowid, text_content, source_app)
                VALUES (new.id, COALESCE(new.text_content, ''), COALESCE(new.source_app, ''));
            END;
            PRAGMA user_version = 2;",
        )
        .expect("create v2 schema");
        conn.execute(
            "INSERT INTO clipboard_items
                (kind, image_path, image_width, image_height, content_hash, pinned, updated_at_ms)
             VALUES ('image', ?1, 10, 10, 'hash1', 0, 1000),
                    ('image', ?2, 10, 10, 'hash2', 0, 2000)",
            rusqlite::params![
                img1.to_string_lossy().as_ref(),
                img2.to_string_lossy().as_ref(),
            ],
        )
        .expect("seed v2 image rows");
    }

    let service = ClipboardService::open(&db_path, &images_dir).expect("migrate v2 to v3");
    // Delete files on disk after migration to prove budget pruning uses backfilled DB column,
    // not live fs::metadata syscalls inside the transaction.
    fs::remove_file(&img1).expect("remove img1");
    fs::remove_file(&img2).expect("remove img2");

    let pruned = service
        .set_limits(10, 80)
        .expect("prune by backfilled size");
    assert_eq!(
        pruned, 1,
        "must prune oldest image using backfilled image_size_bytes"
    );
    assert_eq!(service.count().expect("remaining count"), 1);

    drop(service);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn search_summaries_truncates_long_text_while_preserving_char_count_and_full_get_text() {
    let dir = make_temp_dir("summary");
    let service = ClipboardService::open_in_memory(&dir).expect("open store");

    let long_text = format!("标题行\n{}", "汉".repeat(1_200));
    let saved = service
        .upsert(NewClipboardItem::Text {
            text: long_text.clone(),
            source_app: Some("Notepad".to_owned()),
        })
        .expect("upsert long text");

    let summaries = service
        .search_summaries(&ClipboardQuery::new())
        .expect("search summaries");
    assert_eq!(summaries.len(), 1);
    let summary = &summaries[0];
    assert_eq!(summary.id, saved.id);
    assert!(summary.is_text_truncated);
    assert_eq!(summary.char_count(), long_text.chars().count());
    assert_eq!(
        summary
            .text_content
            .as_deref()
            .expect("summary text")
            .chars()
            .count(),
        512
    );

    let full = service
        .get_text(saved.id)
        .expect("get_text succeeds")
        .expect("full text present");
    assert_eq!(full, long_text);

    let _ = fs::remove_dir_all(&dir);
}
