use super::*;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

fn make_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("win_notch_bh_store_{tag}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn ingest_deduplicates_bumps_timestamp_and_checks_existence() {
    let dir = make_temp_dir("ingest");
    let file_a = dir.join("alpha.txt");
    let sub_dir = dir.join("folder_b");
    fs::write(&file_a, b"original-content").expect("write file_a");
    fs::create_dir_all(&sub_dir).expect("create sub_dir");

    let service = BlackholeService::open_in_memory().expect("open in-memory store");
    let summary1 = service
        .ingest_paths(&[file_a.clone(), sub_dir.clone()])
        .expect("first ingest succeeds");
    assert_eq!(summary1.inserted, 2);
    assert_eq!(summary1.updated, 0);
    assert_eq!(summary1.total_processed, 2);
    assert_eq!(summary1.total_count, 2);

    let initial_list = service.list().expect("list succeeds");
    assert_eq!(initial_list.len(), 2);
    assert_eq!(initial_list[0].name, "folder_b");
    assert!(initial_list[0].is_dir);
    assert!(initial_list[0].exists);
    assert_eq!(initial_list[1].name, "alpha.txt");
    assert!(!initial_list[1].is_dir);
    assert_eq!(initial_list[1].size_bytes, 16);
    assert_eq!(initial_list[1].ext.as_deref(), Some("txt"));
    assert!(initial_list[1].exists);

    let prev_ts = initial_list[1].added_at_ms;
    let summary2 = service
        .ingest_paths(std::slice::from_ref(&file_a))
        .expect("duplicate ingest succeeds");
    assert_eq!(summary2.inserted, 0);
    assert_eq!(summary2.updated, 1);
    assert_eq!(summary2.total_processed, 1);
    assert_eq!(summary2.total_count, 2);
    assert_eq!(service.count().expect("count succeeds"), 2);

    let bumped_list = service.list().expect("bumped list succeeds");
    assert_eq!(bumped_list[0].name, "alpha.txt");
    assert!(bumped_list[0].added_at_ms > prev_ts);

    assert_eq!(
        fs::read(&file_a).expect("original file readable"),
        b"original-content"
    );

    fs::remove_file(&file_a).expect("delete temp file");
    let after_delete = service.list().expect("list after delete succeeds");
    assert!(!after_delete[0].exists);
    assert!(after_delete[1].exists);

    assert!(service.remove(after_delete[0].id).expect("remove succeeds"));
    assert_eq!(service.count().expect("count after remove"), 1);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn remove_prune_and_clear_never_delete_original_disk_files() {
    let dir = make_temp_dir("safety");
    let keep_a = dir.join("keep_a.txt");
    let keep_b = dir.join("keep_b.txt");
    let vanish = dir.join("vanish.txt");
    fs::write(&keep_a, b"aaa").expect("write keep_a");
    fs::write(&keep_b, b"bbb").expect("write keep_b");
    fs::write(&vanish, b"ccc").expect("write vanish");

    let service = BlackholeService::open_in_memory().expect("open store");
    service
        .ingest_paths(&[keep_a.clone(), keep_b.clone(), vanish.clone()])
        .expect("ingest succeeds");

    fs::remove_file(&vanish).expect("simulate user deleting vanish.txt");
    let (pruned, remaining) = service.prune_missing().expect("prune_missing succeeds");
    assert_eq!(pruned, 1);
    assert_eq!(remaining, 2);
    assert_eq!(fs::read(&keep_a).expect("keep_a intact"), b"aaa");
    assert_eq!(fs::read(&keep_b).expect("keep_b intact"), b"bbb");

    let list = service.list_files().expect("list_files succeeds");
    let after_remove = service
        .remove_file(list[0].id)
        .expect("remove_file succeeds");
    assert_eq!(after_remove, 1);
    assert_eq!(fs::read(&keep_a).expect("keep_a intact"), b"aaa");
    assert_eq!(fs::read(&keep_b).expect("keep_b intact"), b"bbb");

    let cleared = service.clear_all().expect("clear_all succeeds");
    assert_eq!(cleared, 1);
    assert_eq!(service.count().expect("count zero"), 0);
    assert_eq!(
        fs::read(&keep_a).expect("keep_a intact after clear"),
        b"aaa"
    );
    assert_eq!(
        fs::read(&keep_b).expect("keep_b intact after clear"),
        b"bbb"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clear_all_truncates_wal_and_stays_flat_on_repeat_calls() {
    let dir = make_temp_dir("wal");
    let db_path = dir.join("blackhole.db");
    let wal_path = dir.join("blackhole.db-wal");
    let mut files = Vec::new();
    for i in 0..30 {
        let p = dir.join(format!("sample_{i}.txt"));
        fs::write(&p, b"hello").expect("write sample");
        files.push(p);
    }

    let service = BlackholeService::open(&db_path).expect("open disk store");
    service.ingest_paths(&files).expect("ingest samples");
    assert!(fs::metadata(&wal_path).map_or(0, |m| m.len()) > 0);

    assert_eq!(service.clear_all().expect("first clear_all"), 30);
    let after_wal = fs::metadata(&wal_path).map_or(0, |m| m.len());
    let after_db = fs::metadata(&db_path).map_or(0, |m| m.len());
    assert_eq!(after_wal, 0, "WAL must be truncated after clear_all");

    assert_eq!(service.clear_all().expect("second clear_all"), 0);
    let after_second_db = fs::metadata(&db_path).map_or(0, |m| m.len());
    assert_eq!(fs::metadata(&wal_path).map_or(0, |m| m.len()), 0);
    assert!(
        after_second_db <= after_db,
        "db must not grow: {after_second_db} > {after_db}"
    );

    assert_eq!(service.clear_all().expect("third clear_all"), 0);
    let after_third_db = fs::metadata(&db_path).map_or(0, |m| m.len());
    assert_eq!(fs::metadata(&wal_path).map_or(0, |m| m.len()), 0);
    assert!(
        after_third_db <= after_second_db,
        "db must not grow: {after_third_db} > {after_second_db}"
    );

    drop(service);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn migrates_legacy_table_without_tag_column_losslessly() {
    let dir = make_temp_dir("migrate_tag");
    let db_path = dir.join("legacy_blackhole.db");
    let sample = dir.join("legacy.pdf");
    fs::write(&sample, b"pdf-bytes").expect("write legacy sample");

    {
        let conn = Connection::open(&db_path).expect("open legacy sqlite");
        conn.execute_batch(
            "CREATE TABLE stashed_files (
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                path_key    TEXT NOT NULL UNIQUE,
                path        TEXT NOT NULL,
                name        TEXT NOT NULL,
                size_bytes  INTEGER NOT NULL,
                is_dir      INTEGER NOT NULL,
                ext         TEXT,
                added_at_ms INTEGER NOT NULL
            );",
        )
        .expect("create legacy schema");
        conn.execute(
            "INSERT INTO stashed_files (path_key, path, name, size_bytes, is_dir, ext, added_at_ms)
             VALUES (?1, ?2, ?3, ?4, 0, 'pdf', 1000)",
            params![
                sample.to_string_lossy().to_lowercase(),
                sample.to_string_lossy().as_ref(),
                "legacy.pdf",
                9_i64,
            ],
        )
        .expect("insert legacy row");
    }

    let service = BlackholeService::open(&db_path).expect("migrate legacy db");
    let items = service.list_files().expect("list after migration");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "legacy.pdf");
    assert_eq!(items[0].tag, None);
    assert_eq!(items[0].display_name(), "legacy.pdf");

    assert!(
        service
            .set_item_tag(items[0].id, Some("  合同扫描件 ".to_owned()))
            .expect("set tag after migration")
    );
    let after = service.list_files().expect("list after tag");
    assert_eq!(after[0].tag.as_deref(), Some("合同扫描件"));
    assert_eq!(after[0].display_name(), "合同扫描件");

    drop(service);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn set_item_tag_sets_updates_and_clears_whitespace_to_none() {
    let dir = make_temp_dir("tag_crud");
    let sample = dir.join("notes.md");
    fs::write(&sample, b"# hi").expect("write sample");

    let service = BlackholeService::open_in_memory().expect("open store");
    service
        .ingest_paths(std::slice::from_ref(&sample))
        .expect("ingest");
    let id = service.list_files().expect("list")[0].id;

    assert!(
        service
            .set_item_tag(id, Some("  周报草稿  ".to_owned()))
            .expect("set tag")
    );
    let list = service.list_files().expect("list");
    assert_eq!(list[0].tag.as_deref(), Some("周报草稿"));
    assert_eq!(list[0].display_name(), "周报草稿");

    assert!(
        service
            .set_item_tag(id, Some("最终周报".to_owned()))
            .expect("update tag")
    );
    let list = service.list_files().expect("list");
    assert_eq!(list[0].tag.as_deref(), Some("最终周报"));
    assert_eq!(list[0].display_name(), "最终周报");

    assert!(
        service
            .set_item_tag(id, Some("   \t\n ".to_owned()))
            .expect("clear tag with whitespace")
    );
    let list = service.list_files().expect("list");
    assert_eq!(list[0].tag, None);
    assert_eq!(list[0].display_name(), "notes.md");

    // Re-setting and clearing with None also works.
    assert!(
        service
            .set_item_tag(id, Some("临时".to_owned()))
            .expect("re-set tag")
    );
    assert!(service.set_item_tag(id, None).expect("clear with None"));
    let list = service.list_files().expect("list");
    assert_eq!(list[0].tag, None);

    // Non-existent id returns false cleanly.
    assert!(
        !service
            .set_item_tag(999_999, Some("x".to_owned()))
            .expect("missing id")
    );

    let _ = fs::remove_dir_all(&dir);
}
