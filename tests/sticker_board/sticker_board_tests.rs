use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use image::{ColorType, ImageEncoder as _, RgbaImage, codecs::png::PngEncoder};
use sticker_board::{
    STICKER_DEFAULT_MAX_EDGE, STICKER_MAX_ZOOM_EDGE, STICKER_MIN_EDGE, StickerBoardService,
    StickerSource, compute_initial_window_size, compute_scaled_window_size,
    is_supported_image_path,
};

fn make_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("winnotch_sticker_db_{label}_{nanos}"));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn encode_test_png(width: u32, height: u32) -> Vec<u8> {
    let img = RgbaImage::from_pixel(width, height, image::Rgba([40, 140, 220, 255]));
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(img.as_raw(), width, height, ColorType::Rgba8.into())
        .expect("encode png");
    out
}

#[test]
fn add_dedup_persist_and_delete_never_removes_original_file() {
    let dir = make_temp_dir("crud");
    let db_path = dir.join("plugins.db");
    let img_path = dir.join("sample.png");
    std::fs::write(&img_path, encode_test_png(320, 200)).expect("write sample png");

    let service = StickerBoardService::open(&db_path).expect("open empty service");
    let added = service
        .add_from_file(&img_path)
        .expect("add valid png")
        .expect("not duplicate");
    assert_eq!((added.width, added.height), (320, 200));
    assert!(matches!(added.source, StickerSource::FilePath(_)));

    // Duplicate path must be rejected cleanly.
    let dup = service
        .add_from_file(&img_path)
        .expect("dup check succeeds");
    assert!(dup.is_none());

    // Unsupported extension must fail.
    let txt_path = dir.join("note.txt");
    std::fs::write(&txt_path, b"hello").expect("write txt");
    assert!(!is_supported_image_path(&txt_path));
    assert!(service.add_from_file(&txt_path).is_err());

    // In-memory clipboard screenshot stays strictly in memory.
    let mem = service
        .add_from_clipboard_png(encode_test_png(160, 90))
        .expect("add clipboard png")
        .expect("created");
    assert!(matches!(mem.source, StickerSource::MemoryPng(_)));
    let items = service.list().expect("list");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].id, mem.id);

    let (count, bytes) = service.usage().expect("usage");
    assert_eq!(count, 2);
    assert!(bytes > 0);

    // Ensure no stickers/ copy directory was created.
    assert!(!dir.join("stickers").exists());

    // Reopening persists only the FilePath item.
    let reopened = StickerBoardService::open(&db_path).expect("reopen service");
    let reopened_items = reopened.list().expect("list reopened");
    assert_eq!(reopened_items.len(), 1);
    assert_eq!(reopened_items[0].id, added.id);

    // Deleting removes the index entry WITHOUT deleting the original user file.
    let deleted = service.delete(&added.id).expect("delete index entry");
    assert!(deleted);
    assert!(img_path.exists(), "original user image MUST remain intact");
    assert!(
        !service
            .delete("missing-id")
            .expect("delete missing returns false")
    );

    // Clear removes all file & memory items (the prior `mem` + newly added pair = 3)
    // without touching original disk files.
    let img2 = dir.join("sample2.png");
    std::fs::write(&img2, encode_test_png(120, 80)).expect("write sample2 png");
    service.add_from_file(&img2).expect("add sample2");
    service
        .add_from_clipboard_png(encode_test_png(90, 90))
        .expect("add mem2");
    assert_eq!(service.list().expect("list before clear").len(), 3);
    assert_eq!(service.clear().expect("clear succeeds"), 3);
    assert!(service.list().expect("list after clear").is_empty());
    assert_eq!(service.clear().expect("clear empty returns 0"), 0);
    assert_eq!(service.usage().expect("usage after clear"), (0, 0));
    assert!(
        img2.exists(),
        "original user image MUST remain intact after clear"
    );
    let reopened_empty = StickerBoardService::open(&db_path).expect("reopen cleared service");
    assert!(reopened_empty.list().expect("list empty").is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reopen_preserves_offline_paths_until_explicit_prune_missing() {
    let dir = make_temp_dir("prune");
    let db_path = dir.join("plugins.db");
    let keep_path = dir.join("keep.png");
    let dead_path = dir.join("dead.png");
    std::fs::write(&keep_path, encode_test_png(100, 100)).expect("write keep");
    std::fs::write(&dead_path, encode_test_png(100, 100)).expect("write dead");

    let service = StickerBoardService::open(&db_path).expect("open service");
    service.add_from_file(&keep_path).expect("add keep");
    service.add_from_file(&dead_path).expect("add dead");
    assert_eq!(service.list().expect("list").len(), 2);

    std::fs::remove_file(&dead_path).expect("simulate offline or deleted image");

    // Startup open must not synchronously stat or destructively delete offline paths.
    let reopened = StickerBoardService::open(&db_path).expect("reopen service");
    assert_eq!(reopened.list().expect("list before prune").len(), 2);

    // Explicit pruning removes only missing paths and leaves valid ones intact.
    assert_eq!(reopened.prune_missing().expect("prune missing"), 1);
    assert_eq!(reopened.prune_missing().expect("prune again no-op"), 0);
    let items = reopened.list().expect("list after prune");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label(), "keep.png");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn initial_and_scaled_window_size_preserve_aspect_and_bounds() {
    assert_eq!(
        compute_initial_window_size(1920, 1080, STICKER_DEFAULT_MAX_EDGE),
        (480.0, 270.0)
    );
    assert_eq!(
        compute_initial_window_size(1000, 2000, STICKER_DEFAULT_MAX_EDGE),
        (240.0, 480.0)
    );
    assert_eq!(
        compute_initial_window_size(300, 200, STICKER_DEFAULT_MAX_EDGE),
        (300.0, 200.0)
    );
    assert_eq!(
        compute_initial_window_size(60, 40, STICKER_DEFAULT_MAX_EDGE),
        (180.0, 120.0)
    );
    // Extreme aspect ratio still clamps inside [120, 480].
    let (ew, eh) = compute_initial_window_size(2000, 100, STICKER_DEFAULT_MAX_EDGE);
    assert!(ew <= STICKER_DEFAULT_MAX_EDGE && eh >= STICKER_MIN_EDGE);

    assert_eq!(
        compute_scaled_window_size(1600, 900, 800.0, STICKER_MIN_EDGE, STICKER_MAX_ZOOM_EDGE),
        (800.0, 450.0)
    );
    assert_eq!(
        compute_scaled_window_size(1600, 900, 5000.0, STICKER_MIN_EDGE, STICKER_MAX_ZOOM_EDGE),
        (1200.0, 675.0)
    );
    assert_eq!(
        compute_scaled_window_size(1600, 900, 20.0, STICKER_MIN_EDGE, STICKER_MAX_ZOOM_EDGE),
        (120.0, 68.0)
    );
}

#[test]
fn deduplicates_identical_in_memory_clipboard_screenshots() {
    let service = StickerBoardService::open_in_memory().expect("open in-memory");
    let png_a = encode_test_png(120, 80);
    let png_b = encode_test_png(64, 64);

    let first = service
        .add_from_clipboard_png(png_a.clone())
        .expect("add a")
        .expect("created a");
    let second = service
        .add_from_clipboard_png(png_b)
        .expect("add b")
        .expect("created b");
    let usage_before = service.usage().expect("usage before dup");

    // Re-pasting png_a must reuse the existing entry and move it to the top without duplicating RAM.
    let dup = service
        .add_from_clipboard_png(png_a)
        .expect("add dup a")
        .expect("returns existing a");
    assert_eq!(dup.id, first.id);
    assert_eq!(service.usage().expect("usage after dup"), usage_before);

    let items = service.list().expect("list");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].id, first.id);
    assert_eq!(items[1].id, second.id);
}
