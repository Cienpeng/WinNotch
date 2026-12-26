use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Windows `ERROR_ACCESS_DENIED` (5) and `ERROR_SHARING_VIOLATION` (32).
const WIN_ERROR_ACCESS_DENIED: i32 = 5;
const WIN_ERROR_SHARING_VIOLATION: i32 = 32;
const RENAME_MAX_ATTEMPTS: usize = 5;

/// Atomically writes `bytes` to `path` via a same-directory temp file, `sync_all`, and rename.
///
/// Retries transient Windows rename failures (`PermissionDenied`, `ResourceBusy`,
/// `ERROR_SHARING_VIOLATION`, `ERROR_ACCESS_DENIED`) caused by antivirus/indexers.
pub fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        ".{}.{}.{}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("winnotch"),
        std::process::id(),
        seq
    );
    let tmp_path = path.with_file_name(tmp_name);

    let write_result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    let mut last_err = None;
    for attempt in 0..RENAME_MAX_ATTEMPTS {
        match std::fs::rename(&tmp_path, path) {
            Ok(()) => return Ok(()),
            Err(err) if is_retryable_rename_error(&err) && attempt + 1 < RENAME_MAX_ATTEMPTS => {
                last_err = Some(err);
                std::thread::sleep(Duration::from_millis(15 * (attempt as u64 + 1)));
            }
            Err(err) => {
                last_err = Some(err);
                break;
            }
        }
    }

    let _ = std::fs::remove_file(&tmp_path);
    Err(last_err.unwrap_or_else(|| std::io::Error::other("atomic rename failed")))
}

/// Atomically writes UTF-8 `text` to `path`.
pub fn write_text_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    write_bytes_atomic(path, text.as_bytes())
}

fn is_retryable_rename_error(err: &std::io::Error) -> bool {
    if matches!(
        err.kind(),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ResourceBusy
    ) {
        return true;
    }
    matches!(
        err.raw_os_error(),
        Some(WIN_ERROR_ACCESS_DENIED | WIN_ERROR_SHARING_VIOLATION)
    )
}
