/// Formats a byte count into a compact human-readable string (`B / KB / MB / GB`).
pub fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

/// Formats `timestamp_ms` relative to `now_ms` in concise Chinese (`刚刚 / N 分钟前 / N 小时前 / N 天前`).
pub fn format_relative_time(timestamp_ms: i64, now_ms: i64) -> String {
    let diff_secs = (now_ms.saturating_sub(timestamp_ms) / 1000).max(0);
    if diff_secs < 60 {
        "刚刚".to_owned()
    } else if diff_secs < 3600 {
        format!("{} 分钟前", diff_secs / 60)
    } else if diff_secs < 86_400 {
        format!("{} 小时前", diff_secs / 3600)
    } else {
        format!("{} 天前", diff_secs / 86_400)
    }
}
