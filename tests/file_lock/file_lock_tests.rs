use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use file_lock::{
    expand_targets, expand_targets_with_limits, format_target_summary, format_targets_tooltip,
};

fn make_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("winnotch_file_lock_{tag}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn deduplicates_direct_file_inputs() {
    let dir = make_temp_dir("dedup");
    let file_a = dir.join("Alpha.txt");
    let file_b = dir.join("Beta.txt");
    fs::write(&file_a, b"a").expect("write a");
    fs::write(&file_b, b"b").expect("write b");

    let dup_a = {
        #[cfg(windows)]
        {
            PathBuf::from(file_a.to_string_lossy().to_uppercase().replace('\\', "/"))
        }
        #[cfg(not(windows))]
        {
            file_a.clone()
        }
    };

    let result = expand_targets(&[file_a.clone(), dup_a, file_b.clone()]);
    assert_eq!(result.files.len(), 2);
    assert!(!result.truncated);
    assert_eq!(result.skipped_symlinks, 0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn expands_nested_directories_and_truncates_by_depth() {
    let dir = make_temp_dir("depth");
    let level1 = dir.join("l1");
    let level2 = level1.join("l2");
    fs::create_dir_all(&level2).expect("create nested dirs");
    fs::write(dir.join("root.txt"), b"0").expect("write root");
    fs::write(level1.join("one.txt"), b"1").expect("write one");
    fs::write(level2.join("two.txt"), b"2").expect("write two");

    let limited = expand_targets_with_limits(std::slice::from_ref(&dir), 1, 256);
    assert_eq!(limited.files.len(), 2);
    assert!(limited.truncated);

    let full = expand_targets_with_limits(std::slice::from_ref(&dir), 4, 256);
    assert_eq!(full.files.len(), 3);
    assert!(!full.truncated);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn truncates_when_file_count_exceeds_limit() {
    let dir = make_temp_dir("limit");
    for idx in 0..10 {
        fs::write(dir.join(format!("file_{idx}.log")), b"x").expect("write file");
    }

    let result = expand_targets_with_limits(std::slice::from_ref(&dir), 6, 4);
    assert_eq!(result.files.len(), 4);
    assert!(result.truncated);

    let exact = expand_targets_with_limits(std::slice::from_ref(&dir), 6, 10);
    assert_eq!(exact.files.len(), 10);
    assert!(!exact.truncated);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn formats_summary_and_tooltip_concisely() {
    assert_eq!(format_target_summary(&[]), "");
    assert_eq!(format_targets_tooltip(&[]), "");

    let single = vec![PathBuf::from(r"C:\Temp\report.pdf")];
    assert_eq!(format_target_summary(&single), "report.pdf");
    assert_eq!(format_targets_tooltip(&single), r"C:\Temp\report.pdf");

    let multi = vec![
        PathBuf::from(r"C:\Temp\a.txt"),
        PathBuf::from(r"C:\Temp\b.txt"),
        PathBuf::from(r"C:\Temp\c.txt"),
        PathBuf::from(r"C:\Temp\d.txt"),
        PathBuf::from(r"C:\Temp\e.txt"),
        PathBuf::from(r"C:\Temp\f.txt"),
    ];
    assert_eq!(format_target_summary(&multi), "a.txt 等 6 项");
    let tooltip = format_targets_tooltip(&multi);
    assert!(tooltip.contains("… 共 6 项"));
}
