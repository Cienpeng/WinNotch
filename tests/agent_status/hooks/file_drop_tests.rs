use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::model::{AgentKind, AgentStatusError};

use super::{
    HermesHookInstaller, HookInstaller, HookStatus, OpenCodeHookInstaller, PiExtensionInstaller,
    WIN_NOTCH_FILE_MARKER,
};

fn fresh_temp_base(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock ok")
        .as_nanos();
    std::env::temp_dir().join(format!("win_notch_drop_test_{tag}_{nanos}"))
}

#[test]
fn opencode_lifecycle_and_unowned_protection() {
    let base = fresh_temp_base("opencode");
    let root = base.join("opencode");
    let target = root.join("plugins").join("winnotch.js");
    let exe = Path::new(r"C:\Apps\winnotch.exe");

    // 1. Missing root returns DirNotFound and never creates directory
    let installer = OpenCodeHookInstaller::with_root(root.clone());
    assert_eq!(installer.status(exe, 27182), HookStatus::DirNotFound);
    assert!(matches!(
        installer.install(exe, 27182),
        Err(AgentStatusError::DirNotFound(_))
    ));
    assert!(!root.exists());

    // 2. Install -> Installed -> PortChanged -> Idempotent overwrite -> Remove -> NotInstalled
    std::fs::create_dir_all(&root).expect("create root");
    assert_eq!(installer.status(exe, 27182), HookStatus::NotInstalled);

    installer.install(exe, 27182).expect("install opencode");
    assert_eq!(installer.status(exe, 27182), HookStatus::Installed);
    let content = std::fs::read_to_string(&target).expect("read plugin");
    assert!(content.starts_with(&format!("// {WIN_NOTCH_FILE_MARKER} port=27182")));
    assert!(content.contains("export const WinNotchPlugin"));
    assert!(content.contains("session.status"));
    assert!(content.contains("session.idle"));
    assert!(content.contains("session.error"));
    assert!(content.contains("permission.updated"));
    assert!(content.contains("permission.asked"));
    assert!(content.contains("permission.replied"));
    assert!(content.contains("AbortSignal.timeout(200)"));

    assert_eq!(installer.status(exe, 28000), HookStatus::PathChanged);
    installer.install(exe, 28000).expect("overwrite port");
    installer.install(exe, 28000).expect("idempotent overwrite");
    assert_eq!(installer.status(exe, 28000), HookStatus::Installed);

    installer.remove().expect("remove opencode");
    assert!(!target.exists());
    assert_eq!(installer.status(exe, 28000), HookStatus::NotInstalled);

    // 3. Unowned same-named user file is protected from overwrite and deletion
    let user_code = "// user custom opencode plugin\nexport default async () => ({});\n";
    std::fs::write(&target, user_code).expect("seed user file");
    assert!(matches!(
        installer.status(exe, 28000),
        HookStatus::InvalidJson(_)
    ));
    assert!(matches!(
        installer.install(exe, 28000),
        Err(AgentStatusError::UnownedFileExists(_))
    ));
    assert!(matches!(
        installer.remove(),
        Err(AgentStatusError::UnownedFileExists(_))
    ));
    assert_eq!(std::fs::read_to_string(&target).expect("read"), user_code);

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn pi_and_oh_my_pi_lifecycle_and_unowned_protection() {
    let base = fresh_temp_base("pi_omp");
    let exe = Path::new(r"C:\Apps\winnotch.exe");

    for (agent, expected_source) in [(AgentKind::Pi, "pi"), (AgentKind::OhMyPi, "omp")] {
        let root = base.join(expected_source);
        let target = root.join("agent").join("extensions").join("winnotch.ts");
        let installer = PiExtensionInstaller::with_paths(agent, root.clone(), target.clone());

        // 1. Missing root does not create directories
        assert_eq!(installer.status(exe, 27182), HookStatus::DirNotFound);
        assert!(matches!(
            installer.install(exe, 27182),
            Err(AgentStatusError::DirNotFound(_))
        ));
        assert!(!root.exists());

        // 2. Lifecycle
        std::fs::create_dir_all(&root).expect("create root");
        assert_eq!(installer.status(exe, 27182), HookStatus::NotInstalled);
        installer.install(exe, 27182).expect("install ts ext");
        assert_eq!(installer.status(exe, 27182), HookStatus::Installed);

        let content = std::fs::read_to_string(&target).expect("read ts ext");
        assert!(content.starts_with(&format!("// {WIN_NOTCH_FILE_MARKER} port=27182")));
        assert!(content.contains(&format!("agent: \"{expected_source}\"")));
        assert!(content.contains(&format!("source={expected_source}&managed_by=winnotch")));
        for event in [
            "before_agent_start",
            "tool_execution_start",
            "ui_prompt_start",
            "ui_prompt_end",
            "turn_end",
            "session_shutdown",
        ] {
            assert!(content.contains(event), "missing event {event}");
        }

        assert_eq!(installer.status(exe, 29000), HookStatus::PathChanged);
        installer.install(exe, 29000).expect("refresh port");
        assert_eq!(installer.status(exe, 29000), HookStatus::Installed);

        installer.remove().expect("remove ts ext");
        assert_eq!(installer.status(exe, 29000), HookStatus::NotInstalled);

        // 3. Unowned protection
        let user_ts = "// hand-written extension\nexport default function () {}\n";
        std::fs::write(&target, user_ts).expect("seed user ts");
        assert!(matches!(
            installer.status(exe, 29000),
            HookStatus::InvalidJson(_)
        ));
        assert!(matches!(
            installer.install(exe, 29000),
            Err(AgentStatusError::UnownedFileExists(_))
        ));
        assert!(matches!(
            installer.remove(),
            Err(AgentStatusError::UnownedFileExists(_))
        ));
        assert_eq!(std::fs::read_to_string(&target).expect("read"), user_ts);
    }

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn hermes_plugin_dir_lifecycle_and_unowned_protection() {
    let base = fresh_temp_base("hermes");
    let root = base.join("hermes");
    let plugin_dir = root.join("plugins").join("winnotch");
    let yaml_path = plugin_dir.join("plugin.yaml");
    let py_path = plugin_dir.join("__init__.py");
    let exe = Path::new(r"C:\Apps\winnotch.exe");

    // 1. Missing root does not create directory
    let installer = HermesHookInstaller::with_root(root.clone());
    assert_eq!(installer.status(exe, 27182), HookStatus::DirNotFound);
    assert!(matches!(
        installer.install(exe, 27182),
        Err(AgentStatusError::DirNotFound(_))
    ));
    assert!(!root.exists());

    // 2. Lifecycle (also ensure config.yaml is never touched)
    std::fs::create_dir_all(&root).expect("create root");
    let user_config = "# keep comments\napi_key: ${HERMES_API_KEY}\n";
    let config_path = root.join("config.yaml");
    std::fs::write(&config_path, user_config).expect("seed config.yaml");

    assert_eq!(installer.status(exe, 27182), HookStatus::NotInstalled);
    installer.install(exe, 27182).expect("install hermes");
    assert_eq!(installer.status(exe, 27182), HookStatus::Installed);

    let yaml = std::fs::read_to_string(&yaml_path).expect("read yaml");
    assert!(yaml.starts_with(&format!("# {WIN_NOTCH_FILE_MARKER} port=27182")));
    assert!(yaml.contains("name: winnotch"));
    for hook in [
        "pre_tool_call",
        "post_tool_call",
        "pre_approval_request",
        "on_human_input_request",
    ] {
        assert!(yaml.contains(hook), "yaml missing {hook}");
    }

    let py = std::fs::read_to_string(&py_path).expect("read py");
    assert!(py.starts_with(&format!("# {WIN_NOTCH_FILE_MARKER} port=27182")));
    assert!(py.contains("def register(ctx):"));
    assert!(py.contains("daemon=True"));
    assert!(py.contains("timeout=0.2"));
    assert!(py.contains("urllib.request"));

    assert_eq!(installer.status(exe, 28100), HookStatus::PathChanged);
    installer.install(exe, 28100).expect("update hermes port");
    assert_eq!(installer.status(exe, 28100), HookStatus::Installed);
    assert_eq!(
        std::fs::read_to_string(&config_path).expect("read config"),
        user_config
    );

    installer.remove().expect("remove hermes");
    assert!(!plugin_dir.exists());
    assert_eq!(installer.status(exe, 28100), HookStatus::NotInstalled);

    // 3. Partial unowned file blocks both install and remove
    std::fs::create_dir_all(&plugin_dir).expect("create plugin dir");
    std::fs::write(
        &yaml_path,
        format!("# {WIN_NOTCH_FILE_MARKER} port=28100\n"),
    )
    .expect("seed owned yaml");
    let custom_py = "# user custom hermes plugin\ndef register(ctx):\n    pass\n";
    std::fs::write(&py_path, custom_py).expect("seed unowned py");

    assert!(matches!(
        installer.status(exe, 28100),
        HookStatus::InvalidJson(_)
    ));
    assert!(matches!(
        installer.install(exe, 28100),
        Err(AgentStatusError::UnownedFileExists(_))
    ));
    assert!(matches!(
        installer.remove(),
        Err(AgentStatusError::UnownedFileExists(_))
    ));
    assert_eq!(std::fs::read_to_string(&py_path).expect("read"), custom_py);
    assert!(yaml_path.exists());

    // 4. Removing owned files preserves unrelated user files placed inside plugin_dir.
    std::fs::remove_file(&py_path).expect("clear custom py");
    installer.install(exe, 28100).expect("reinstall hermes");
    let user_note = plugin_dir.join("notes.txt");
    std::fs::write(&user_note, "keep me").expect("seed user note");
    installer.remove().expect("remove only owned files");
    assert!(!yaml_path.exists());
    assert!(!py_path.exists());
    assert!(plugin_dir.exists());
    assert_eq!(
        std::fs::read_to_string(&user_note).expect("user note preserved"),
        "keep me"
    );

    // 5. Partial installation (one owned file missing) still uninstalls cleanly.
    std::fs::remove_file(&user_note).expect("remove note");
    std::fs::write(
        &yaml_path,
        format!("# {WIN_NOTCH_FILE_MARKER} port=28100\n"),
    )
    .expect("seed partial install");
    installer.remove().expect("remove partial install");
    assert!(!yaml_path.exists());
    assert!(!plugin_dir.exists());

    let _ = std::fs::remove_dir_all(&base);
}
