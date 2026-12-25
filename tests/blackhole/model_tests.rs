use super::*;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

fn make_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("win_notch_bh_model_{tag}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn strip_and_normalize_handles_verbatim_and_duplicates() {
    assert_eq!(
        strip_verbatim_prefix(r"\\?\C:\Temp\a.txt"),
        r"C:\Temp\a.txt"
    );
    assert_eq!(
        strip_verbatim_prefix(r"\\?\UNC\server\share\a.txt"),
        r"\\server\share\a.txt"
    );

    let a = PathBuf::from(r"C:\Temp\Demo.TXT");
    let b = PathBuf::from(r"c:/temp/demo.txt");
    let empty = PathBuf::from("   ");
    let c = PathBuf::from(r"C:\Temp\Other.rs");
    let deduped = deduplicate_paths(&[a.clone(), b, empty, c.clone()]);
    #[cfg(windows)]
    assert_eq!(deduped, vec![a, c]);
    #[cfg(not(windows))]
    assert_eq!(deduped.len(), 3);
}

#[test]
fn probe_file_reads_only_metadata_for_files_and_dirs() {
    let dir = make_temp_dir("probe");
    let file = dir.join("Report.PDF");
    fs::write(&file, b"hello-blackhole").expect("write temp file");

    let probed_file = probe_file_with_key(&file, normalize_path_key(&file)).expect("file probed");
    assert!(!probed_file.is_dir);
    assert_eq!(probed_file.name, "Report.PDF");
    assert_eq!(probed_file.size_bytes, 15);
    assert_eq!(probed_file.ext.as_deref(), Some("pdf"));

    let probed_dir = probe_file_with_key(&dir, normalize_path_key(&dir)).expect("dir probed");
    assert!(probed_dir.is_dir);
    assert_eq!(probed_dir.size_bytes, 0);
    assert_eq!(probed_dir.ext, None);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn categories_size_and_relative_time_format_cleanly() {
    assert_eq!(
        FileCategory::from_metadata(true, Some("png")),
        FileCategory::Folder
    );
    assert_eq!(
        FileCategory::from_metadata(false, Some("PNG")),
        FileCategory::Image
    );
    assert_eq!(
        FileCategory::from_metadata(false, Some("pdf")),
        FileCategory::Document
    );
    assert_eq!(
        FileCategory::from_metadata(false, Some("7z")),
        FileCategory::Archive
    );
    assert_eq!(
        FileCategory::from_metadata(false, Some("rs")),
        FileCategory::Code
    );
    assert_eq!(
        FileCategory::from_metadata(false, None),
        FileCategory::Other
    );

    assert_eq!(format_file_size(0), "0 B");
    assert_eq!(format_file_size(512), "512 B");
    assert_eq!(format_file_size(2048), "2.0 KB");
    assert_eq!(format_file_size(5 * 1024 * 1024), "5.0 MB");
    assert_eq!(format_file_size(3 * 1024 * 1024 * 1024), "3.00 GB");

    let now = 1_000_000_000;
    assert_eq!(format_relative_time(now - 30_000, now), "刚刚");
    assert_eq!(format_relative_time(now - 5 * 60_000, now), "5 分钟前");
    assert_eq!(format_relative_time(now - 3 * 3_600_000, now), "3 小时前");
    assert_eq!(format_relative_time(now - 2 * 86_400_000, now), "2 天前");

    let previewable = StashedFile {
        id: 1,
        path: PathBuf::from("a.png"),
        name: "a.png".to_owned(),
        tag: None,
        size_bytes: 100,
        is_dir: false,
        ext: Some("png".to_owned()),
        added_at_ms: now,
        exists: true,
    };
    assert_eq!(previewable.display_name(), "a.png");
    assert!(previewable.is_previewable_image());
    let missing = StashedFile {
        tag: Some("设计稿".to_owned()),
        exists: false,
        ..previewable
    };
    assert_eq!(missing.display_name(), "设计稿");
    assert!(!missing.is_previewable_image());
}
