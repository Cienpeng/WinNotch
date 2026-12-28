use super::*;
use crate::{AppConfig, FeatureId, FeatureToggles, SidebarTab};

#[test]
fn shortcuts_parse_format_duplicates_and_legacy_compat() {
    let p = ParsedShortcut::parse("shift + ctrl + k").expect("valid combo");
    assert!(p.ctrl && p.shift && !p.alt && !p.win);
    assert_eq!(p.key, "K");
    assert_eq!(p.to_canonical_string(), "Ctrl+Shift+K");
    assert_eq!(p.to_display_string(), "Ctrl + Shift + K");

    let win_combo = ParsedShortcut::parse("meta + control + t").expect("win ctrl t");
    assert_eq!(win_combo.to_canonical_string(), "Win+Ctrl+T");
    assert_eq!(win_combo.to_display_string(), "Win + Ctrl + T");

    let f_key = ParsedShortcut::parse("alt+f9").expect("f9");
    assert_eq!(f_key.to_canonical_string(), "Alt+F9");

    let backslash = ParsedShortcut::parse("alt+backslash").expect("backslash");
    assert_eq!(backslash.to_canonical_string(), "Alt+\\");
    assert_eq!(backslash.to_display_string(), "Alt + \\");

    assert!(ParsedShortcut::parse("").is_err());
    assert!(ParsedShortcut::parse("Ctrl+Alt").is_err());
    assert!(ParsedShortcut::parse("A").is_err());
    assert!(ParsedShortcut::parse("Ctrl+Esc").is_err());
    assert!(ParsedShortcut::parse("Ctrl+A+B").is_err());

    let partial: AppConfig =
        toml::from_str("[shortcuts]\nlauncher = \"ctrl+k\"\n").expect("partial shortcuts");
    assert_eq!(partial.shortcuts().launcher(), "ctrl+k");
    assert_eq!(
        partial.shortcuts().display(ShortcutId::Launcher),
        "Ctrl + K"
    );
    assert_eq!(partial.shortcuts().sidebar(), DEFAULT_SIDEBAR_SHORTCUT);
    assert_eq!(partial.shortcuts().pin_window(), DEFAULT_PIN_SHORTCUT);
    assert_eq!(
        partial.shortcuts().sidebar_blackhole(),
        DEFAULT_SIDEBAR_BLACKHOLE_SHORTCUT
    );
    assert_eq!(
        partial.shortcuts().sidebar_clipboard(),
        DEFAULT_SIDEBAR_CLIPBOARD_SHORTCUT
    );
    assert_eq!(
        partial.shortcuts().sidebar_sticky_note(),
        DEFAULT_SIDEBAR_STICKY_NOTE_SHORTCUT
    );
    assert_eq!(
        partial.shortcuts().sidebar_file_lock(),
        DEFAULT_SIDEBAR_FILE_LOCK_SHORTCUT
    );
    assert_eq!(
        partial.shortcuts().sidebar_sticker_board(),
        DEFAULT_SIDEBAR_STICKER_BOARD_SHORTCUT
    );

    // Corrupt entry in TOML falls back safely to default
    let corrupt: AppConfig =
        toml::from_str("[shortcuts]\nlauncher = \"invalid\"\nsidebar_clipboard = \"bad\"\n")
            .expect("corrupt parses");
    assert_eq!(corrupt.shortcuts().launcher(), DEFAULT_LAUNCHER_SHORTCUT);
    assert_eq!(
        corrupt.shortcuts().display(ShortcutId::Launcher),
        "Alt + Space"
    );
    assert_eq!(
        corrupt.shortcuts().sidebar_clipboard(),
        DEFAULT_SIDEBAR_CLIPBOARD_SHORTCUT
    );

    let mut cfg = ShortcutsConfig::default();
    let dup = ParsedShortcut::parse("alt+\\").expect("sidebar");
    assert_eq!(
        cfg.find_duplicate(ShortcutId::Launcher, &dup),
        Some(ShortcutId::Sidebar)
    );
    let tab_dup = ParsedShortcut::parse("alt+shift+2").expect("clipboard tab");
    assert_eq!(
        cfg.find_duplicate(ShortcutId::SidebarBlackhole, &tab_dup),
        Some(ShortcutId::SidebarClipboard)
    );
    assert!(
        cfg.set(ShortcutId::Launcher, "Ctrl+Shift+Space")
            .expect("set")
    );
    assert_eq!(cfg.launcher(), "Ctrl+Shift+Space");
    assert!(
        !cfg.set(ShortcutId::Launcher, "ctrl+shift+space")
            .expect("same")
    );
    assert!(
        cfg.set(ShortcutId::SidebarStickerBoard, "Ctrl+Alt+5")
            .expect("set sticker board")
    );
    assert_eq!(cfg.sidebar_sticker_board(), "Ctrl+Alt+5");

    // Clearing disables a shortcut cleanly and persists as empty string in TOML
    assert!(cfg.clear(ShortcutId::SidebarClipboard));
    assert!(!cfg.clear(ShortcutId::SidebarClipboard));
    assert!(!cfg.is_set(ShortcutId::SidebarClipboard));
    assert_eq!(cfg.sidebar_clipboard(), "");
    assert_eq!(cfg.parsed(ShortcutId::SidebarClipboard), None);
    assert_eq!(cfg.display_opt(ShortcutId::SidebarClipboard), None);
    assert_eq!(cfg.display(ShortcutId::SidebarClipboard), "未设置");

    let cleared_toml: AppConfig =
        toml::from_str("[shortcuts]\nsidebar_clipboard = \"\"\n").expect("empty clears shortcut");
    assert!(
        !cleared_toml
            .shortcuts()
            .is_set(ShortcutId::SidebarClipboard)
    );
    assert_eq!(
        cleared_toml
            .shortcuts()
            .parsed(ShortcutId::SidebarClipboard),
        None
    );
    assert!(cleared_toml.shortcuts().is_set(ShortcutId::Launcher));
}

#[test]
fn sidebar_tab_shortcuts_respect_feature_toggles() {
    let all_on = FeatureToggles::new();
    for id in ShortcutId::ALL {
        assert!(id.is_enabled_under(&all_on));
    }

    let clipboard_off = all_on.with_enabled(FeatureId::Clipboard, false);
    assert!(!ShortcutId::SidebarClipboard.is_enabled_under(&clipboard_off));
    assert!(ShortcutId::SidebarBlackhole.is_enabled_under(&clipboard_off));
    assert!(ShortcutId::Sidebar.is_enabled_under(&clipboard_off));
    assert!(!SidebarTab::Clipboard.is_enabled(&clipboard_off));
    assert_eq!(
        SidebarTab::Clipboard.shortcut_id(),
        ShortcutId::SidebarClipboard
    );

    let all_sidebar_off = FeatureToggles::new()
        .with_enabled(FeatureId::Blackhole, false)
        .with_enabled(FeatureId::Clipboard, false)
        .with_enabled(FeatureId::StickyNote, false)
        .with_enabled(FeatureId::FileLock, false)
        .with_enabled(FeatureId::StickerBoard, false);
    assert!(!ShortcutId::Sidebar.is_enabled_under(&all_sidebar_off));
    for id in ShortcutId::SIDEBAR_TABS {
        assert!(!id.is_enabled_under(&all_sidebar_off));
    }
    assert!(ShortcutId::Launcher.is_enabled_under(&all_sidebar_off));
}
