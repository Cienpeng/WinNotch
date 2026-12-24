use super::*;
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock ok")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("win_notch_hook_test_{tag}_{nanos}"));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn claude_install_preserves_unknown_fields_is_idempotent_and_removes_cleanly() {
    let dir = temp_dir("claude");
    let path = dir.join("settings.json");
    let original = json!({
        "model": "claude-sonnet-4",
        "permissions": { "allow": ["Bash(cargo test)"] },
        "customUnknown": { "keep": true },
        "hooks": {
            "Stop": [
                { "hooks": [{ "type": "command", "command": "echo user-stop" }] }
            ],
            "PreToolUse": [
                { "matcher": "Edit", "hooks": [{ "type": "command", "command": "echo lint" }] }
            ],
            "EmptyUser": []
        }
    });
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&original).expect("json"),
    )
    .expect("seed settings.json");

    let installer = ClaudeHookInstaller::with_path(path.clone());
    let exe = Path::new(r"C:\Apps\winnotch.exe");
    assert_eq!(installer.status(exe, 27182), HookStatus::NotInstalled);

    installer.install(exe, 27182).expect("first install");
    installer.install(exe, 27182).expect("second install");
    assert_eq!(installer.status(exe, 27182), HookStatus::Installed);

    let after_install = read_json_object(&path).expect("read").expect("exists");
    assert_eq!(after_install["model"], "claude-sonnet-4");
    assert_eq!(after_install["customUnknown"]["keep"], true);
    assert_eq!(after_install["permissions"]["allow"][0], "Bash(cargo test)");
    assert_eq!(
        after_install["hooks"]["PreToolUse"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        after_install["hooks"]["EmptyUser"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    // Stop has 1 user hook + exactly 1 WinNotch hook (idempotent after 2 installs)
    assert_eq!(after_install["hooks"]["Stop"].as_array().unwrap().len(), 2);
    assert_eq!(
        collect_owned_hooks(&after_install, is_owned_http_hook).len(),
        4
    );

    // Changing port reports PathChanged and reinstalling updates it
    assert_eq!(installer.status(exe, 28000), HookStatus::PathChanged);
    installer.install(exe, 28000).expect("update port");
    assert_eq!(installer.status(exe, 28000), HookStatus::Installed);

    // Remove strips only WinNotch entries and preserves original structure
    installer.remove().expect("remove");
    assert_eq!(installer.status(exe, 28000), HookStatus::NotInstalled);
    let after_remove = read_json_object(&path).expect("read").expect("exists");
    assert_eq!(after_remove, original);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn codex_detects_path_change_and_corrupt_json_circuit_breaker() {
    let dir = temp_dir("codex");
    let codex_path = dir.join("codex_hooks.json");
    let exe_v1 = Path::new(r"C:\Program Files\WinNotch v1\winnotch.exe");
    let exe_v2 = Path::new(r"D:\Tools\WinNotch v2\winnotch.exe");

    let codex = CodexHookInstaller::with_path(codex_path.clone());
    codex.install(exe_v1, 27182).expect("install codex v1");
    assert_eq!(codex.status(exe_v1, 27182), HookStatus::Installed);
    assert_eq!(codex.status(exe_v2, 27182), HookStatus::PathChanged);

    // Quotes wrap path with spaces
    let content = std::fs::read_to_string(&codex_path).expect("read codex");
    assert!(content.contains("\\\"C:\\\\Program Files\\\\WinNotch v1\\\\winnotch.exe\\\""));

    codex.install(exe_v2, 27182).expect("update codex v2");
    assert_eq!(codex.status(exe_v2, 27182), HookStatus::Installed);

    // Corrupt JSON triggers circuit breaker and leaves original bytes untouched
    let broken = "{ \"hooks\": [ broken json !!!";
    std::fs::write(&codex_path, broken).expect("write broken json");
    assert!(matches!(
        codex.status(exe_v2, 27182),
        HookStatus::InvalidJson(_)
    ));
    assert!(matches!(
        codex.install(exe_v2, 27182),
        Err(AgentStatusError::InvalidJson(_))
    ));
    assert!(matches!(
        codex.remove(),
        Err(AgentStatusError::InvalidJson(_))
    ));
    assert_eq!(std::fs::read_to_string(&codex_path).expect("read"), broken);

    let _ = std::fs::remove_dir_all(&dir);
}
