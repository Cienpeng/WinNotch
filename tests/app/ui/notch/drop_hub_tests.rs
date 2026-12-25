use std::path::PathBuf;

use core_state::{FeatureId, FeatureToggles};

use super::*;

#[test]
fn visible_drop_targets_respects_all_feature_toggles() {
    let all_on = FeatureToggles::new();
    let img_paths = [PathBuf::from(r"C:\shots\preview.png")];
    assert_eq!(
        visible_drop_targets(&all_on, &img_paths),
        vec![
            DropTarget::Blackhole,
            DropTarget::FileLock,
            DropTarget::StickerBoard,
        ]
    );

    let only_blackhole = FeatureToggles::new()
        .with_enabled(FeatureId::FileLock, false)
        .with_enabled(FeatureId::StickerBoard, false);
    assert_eq!(
        visible_drop_targets(&only_blackhole, &img_paths),
        vec![DropTarget::Blackhole]
    );

    let only_file_lock = FeatureToggles::new()
        .with_enabled(FeatureId::Blackhole, false)
        .with_enabled(FeatureId::StickerBoard, false);
    assert_eq!(
        visible_drop_targets(&only_file_lock, &img_paths),
        vec![DropTarget::FileLock]
    );

    let only_sticker = FeatureToggles::new()
        .with_enabled(FeatureId::Blackhole, false)
        .with_enabled(FeatureId::FileLock, false);
    assert_eq!(
        visible_drop_targets(&only_sticker, &img_paths),
        vec![DropTarget::StickerBoard]
    );

    let all_off = FeatureToggles::new()
        .with_enabled(FeatureId::Blackhole, false)
        .with_enabled(FeatureId::FileLock, false)
        .with_enabled(FeatureId::StickerBoard, false);
    assert!(!has_any_drop_hub_feature(&all_off));
    assert!(visible_drop_targets(&all_off, &img_paths).is_empty());
    assert!(visible_drop_targets(&all_off, &[]).is_empty());
}

#[test]
fn sticker_board_visibility_depends_on_image_paths_when_paths_known() {
    let all_on = FeatureToggles::new();

    // Before ExternalPaths exposes paths (early drag wake), keep StickerBoard visible if enabled.
    assert_eq!(
        visible_drop_targets(&all_on, &[]),
        vec![
            DropTarget::Blackhole,
            DropTarget::FileLock,
            DropTarget::StickerBoard,
        ]
    );

    // Non-image files hide StickerBoard slot.
    let docs = [
        PathBuf::from(r"C:\docs\report.pdf"),
        PathBuf::from(r"C:\docs\notes.txt"),
        PathBuf::from(r"C:\docs\folder"),
    ];
    assert_eq!(
        visible_drop_targets(&all_on, &docs),
        vec![DropTarget::Blackhole, DropTarget::FileLock]
    );

    // Mixed paths containing at least one supported image (case-insensitive) show StickerBoard.
    for ext in ["png", "PNG", "jpg", "JPEG", "webp", "BMP"] {
        let mixed = [
            PathBuf::from(r"C:\docs\readme.md"),
            PathBuf::from(format!(r"C:\shots\sample.{ext}")),
        ];
        assert_eq!(
            visible_drop_targets(&all_on, &mixed),
            vec![
                DropTarget::Blackhole,
                DropTarget::FileLock,
                DropTarget::StickerBoard,
            ],
            "expected StickerBoard visible for extension {ext}"
        );
    }

    // Unsupported image-like extension (e.g. .svg / .gif) does not trigger StickerBoard.
    let unsupported = [
        PathBuf::from(r"C:\shots\icon.svg"),
        PathBuf::from(r"C:\shots\anim.gif"),
    ];
    assert_eq!(
        visible_drop_targets(&all_on, &unsupported),
        vec![DropTarget::Blackhole, DropTarget::FileLock]
    );
}

#[test]
fn filter_supported_image_paths_preserves_only_valid_extensions() {
    let input = [
        PathBuf::from(r"C:\a\one.png"),
        PathBuf::from(r"C:\a\doc.txt"),
        PathBuf::from(r"C:\a\two.JPEG"),
        PathBuf::from(r"C:\a\three.webp"),
        PathBuf::from(r"C:\a\four.bmp"),
        PathBuf::from(r"C:\a\archive.zip"),
    ];
    assert_eq!(
        filter_supported_image_paths(&input),
        vec![
            PathBuf::from(r"C:\a\one.png"),
            PathBuf::from(r"C:\a\two.JPEG"),
            PathBuf::from(r"C:\a\three.webp"),
            PathBuf::from(r"C:\a\four.bmp"),
        ]
    );
}

#[test]
fn format_paths_for_clipboard_handles_empty_single_and_multiple() {
    assert_eq!(format_paths_for_clipboard(&[]), "");

    let single = [PathBuf::from(r"D:\Work\report.pdf")];
    assert_eq!(format_paths_for_clipboard(&single), r"D:\Work\report.pdf");

    let multi = [
        PathBuf::from(r"D:\Work\a.png"),
        PathBuf::from(r"D:\Work\b.txt"),
        PathBuf::from(r"D:\Work\folder"),
    ];
    assert_eq!(
        format_paths_for_clipboard(&multi),
        "D:\\Work\\a.png\nD:\\Work\\b.txt\nD:\\Work\\folder"
    );
}

#[test]
fn drop_hub_body_size_adapts_to_slot_count_and_pet() {
    assert_eq!(
        drop_hub_body_size(1, true),
        (210.0, DROP_HUB_HEIGHT_WITH_PET)
    );
    assert_eq!(
        drop_hub_body_size(2, true),
        (286.0, DROP_HUB_HEIGHT_WITH_PET)
    );
    assert_eq!(
        drop_hub_body_size(3, true),
        (360.0, DROP_HUB_HEIGHT_WITH_PET)
    );
    assert_eq!(
        drop_hub_body_size(3, false),
        (360.0, DROP_HUB_HEIGHT_NO_PET)
    );
}
