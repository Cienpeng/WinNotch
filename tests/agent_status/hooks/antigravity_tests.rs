use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock ok")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("win_notch_ag_test_{tag}_{nanos}"));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn antigravity_uses_flat_named_schema_and_minimal_quoting() {
    let dir = temp_dir("schema");
    let path = dir.join("hooks.json");
    let exe_plain = Path::new(r"D:\Tools\WinNotch\winnotch.exe");
    let exe_spaces = Path::new(r"C:\Program Files\WinNotch\winnotch.exe");

    let installer = AntigravityHookInstaller::with_path(path.clone());
    assert_eq!(installer.status(exe_plain, 27182), HookStatus::NotInstalled);

    installer.install(exe_plain, 27182).expect("install plain");
    installer
        .install(exe_plain, 27182)
        .expect("idempotent reinstall");
    assert_eq!(installer.status(exe_plain, 27182), HookStatus::Installed);

    let root = read_json_object(&path).expect("read").expect("exists");
    assert!(root.get("hooks").is_none());
    let named = &root["winnotch"];
    assert_eq!(named["enabled"], true);
    for (event, state) in ANTIGRAVITY_EVENT_MAP {
        let handlers = named[event].as_array().expect("flat array");
        assert_eq!(handlers.len(), 1);
        assert!(handlers[0].get("hooks").is_none());
        assert_eq!(handlers[0]["type"], "command");
        assert_eq!(handlers[0]["timeout"], 5);
        assert_eq!(
            handlers[0]["command"],
            format!(
                r"D:\Tools\WinNotch\winnotch.exe --winnotch-hook --agent antigravity --state {state}"
            )
        );
    }

    // Switching to exe path with spaces reports PathChanged and wraps path in quotes
    assert_eq!(installer.status(exe_spaces, 27182), HookStatus::PathChanged);
    installer
        .install(exe_spaces, 27182)
        .expect("install spaces");
    assert_eq!(installer.status(exe_spaces, 27182), HookStatus::Installed);

    let updated = read_json_object(&path).expect("read").expect("exists");
    assert_eq!(
        updated["winnotch"]["Stop"][0]["command"],
        r#""C:\Program Files\WinNotch\winnotch.exe" --winnotch-hook --agent antigravity --state done"#
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn antigravity_preserves_other_top_level_hooks_and_cleans_legacy_residue() {
    let dir = temp_dir("legacy");
    let path = dir.join("hooks.json");
    let exe = Path::new(r"D:\WinNotch\winnotch.exe");

    // Case 1: Only legacy WinNotch entries + another top-level user hook
    let seeded_only_legacy = json!({
        "my-logger": {
            "enabled": true,
            "Stop": [{ "type": "command", "command": "echo done" }]
        },
        "hooks": {
            "SessionStart": [
                { "hooks": [{ "type": "command", "command": "\"C:\\Old\\winnotch.exe\" --winnotch-hook --agent antigravity --state working" }] }
            ],
            "Stop": [
                { "hooks": [{ "type": "command", "command": "\"C:\\Old\\winnotch.exe\" --winnotch-hook --agent antigravity --state done" }] }
            ]
        }
    });
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&seeded_only_legacy).expect("json"),
    )
    .expect("seed");

    let installer = AntigravityHookInstaller::with_path(path.clone());
    assert_eq!(installer.status(exe, 27182), HookStatus::PathChanged);

    installer.install(exe, 27182).expect("migrate legacy");
    assert_eq!(installer.status(exe, 27182), HookStatus::Installed);
    let migrated = read_json_object(&path).expect("read").expect("exists");
    assert!(migrated.get("hooks").is_none());
    assert_eq!(migrated["my-logger"], seeded_only_legacy["my-logger"]);
    assert_eq!(migrated["winnotch"]["enabled"], true);

    installer.remove().expect("remove");
    assert_eq!(installer.status(exe, 27182), HookStatus::NotInstalled);
    let removed = read_json_object(&path).expect("read").expect("exists");
    assert_eq!(
        removed,
        json!({ "my-logger": seeded_only_legacy["my-logger"] })
    );

    // Case 2: Mixed legacy WinNotch + user entry under "hooks" preserves user entry
    let seeded_mixed = json!({
        "hooks": {
            "Stop": [
                { "hooks": [{ "type": "command", "command": "echo keep-me" }] },
                { "hooks": [{ "type": "command", "command": "\"C:\\Old\\winnotch.exe\" --winnotch-hook --agent antigravity --state done" }] }
            ]
        }
    });
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&seeded_mixed).expect("json"),
    )
    .expect("seed mixed");
    installer.install(exe, 27182).expect("install over mixed");
    let after_mixed = read_json_object(&path).expect("read").expect("exists");
    assert_eq!(
        after_mixed["hooks"]["Stop"][0]["hooks"][0]["command"],
        "echo keep-me"
    );
    assert_eq!(after_mixed["hooks"]["Stop"].as_array().unwrap().len(), 1);
    assert!(after_mixed.get("winnotch").is_some());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn antigravity_protects_unowned_win_notch_key_and_corrupt_json() {
    let dir = temp_dir("protect");
    let path = dir.join("hooks.json");
    let exe = Path::new(r"D:\WinNotch\winnotch.exe");
    let installer = AntigravityHookInstaller::with_path(path.clone());

    let user_entry = json!({
        "winnotch": {
            "enabled": true,
            "Stop": [{ "type": "command", "command": "echo custom-user-script" }]
        }
    });
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&user_entry).expect("json"),
    )
    .expect("seed user entry");
    assert!(matches!(
        installer.status(exe, 27182),
        HookStatus::InvalidJson(_)
    ));
    assert!(matches!(
        installer.install(exe, 27182),
        Err(AgentStatusError::UnownedFileExists(_))
    ));
    assert!(matches!(
        installer.remove(),
        Err(AgentStatusError::UnownedFileExists(_))
    ));
    assert_eq!(
        read_json_object(&path).expect("read").expect("exists"),
        user_entry
    );

    let broken = "{ \"winnotch\": [ broken";
    std::fs::write(&path, broken).expect("write broken");
    assert!(matches!(
        installer.status(exe, 27182),
        HookStatus::InvalidJson(_)
    ));
    assert!(matches!(
        installer.install(exe, 27182),
        Err(AgentStatusError::InvalidJson(_))
    ));
    assert_eq!(std::fs::read_to_string(&path).expect("read"), broken);

    let _ = std::fs::remove_dir_all(&dir);
}
