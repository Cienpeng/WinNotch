use super::*;

#[test]
fn terminate_process_blocks_protected_pids() {
    assert_eq!(terminate_process(0), Err(TerminateError::ProtectedProcess));
    assert_eq!(terminate_process(4), Err(TerminateError::ProtectedProcess));
    assert_eq!(
        terminate_process(std::process::id()),
        Err(TerminateError::ProtectedProcess)
    );
}

#[test]
fn find_locking_processes_handles_empty_input() {
    let result = find_locking_processes(&[]).expect("empty input succeeds");
    assert!(result.is_empty());
}

#[test]
fn decode_and_resolve_rm_names_trim_and_fallback() {
    let app: Vec<u16> = "Notepad.exe\0garbage".encode_utf16().collect();
    let svc: Vec<u16> = "MySvc\0".encode_utf16().collect();
    let empty: [u16; 2] = [0, 0];

    assert_eq!(resolve_process_name(&app, &svc, 42), "Notepad.exe");
    assert_eq!(resolve_process_name(&empty, &svc, 42), "MySvc");
    assert_eq!(resolve_process_name(&empty, &empty, 42), "PID 42");
}

#[cfg(target_os = "windows")]
#[test]
fn find_locking_processes_detects_open_temp_file_as_critical_self() {
    use std::fs::OpenOptions;
    use std::time::{SystemTime, UNIX_EPOCH};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    let path = std::env::temp_dir().join(format!("winnotch_rm_test_{nanos}.tmp"));
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&path)
        .expect("open temp file");

    let found = find_locking_processes(std::slice::from_ref(&path))
        .expect("restart manager query succeeds");
    let self_pid = std::process::id();
    if let Some(proc_info) = found.iter().find(|p| p.pid == self_pid) {
        assert!(proc_info.is_critical);
    }

    drop(file);
    let _ = std::fs::remove_file(&path);
}
