use super::*;
use crate::AppConfig;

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

    // Corrupt entry in TOML falls back safely to default
    let corrupt: AppConfig =
        toml::from_str("[shortcuts]\nlauncher = \"invalid\"\n").expect("corrupt parses");
    assert_eq!(corrupt.shortcuts().launcher(), DEFAULT_LAUNCHER_SHORTCUT);
    assert_eq!(
        corrupt.shortcuts().display(ShortcutId::Launcher),
        "Alt + Space"
    );

    let mut cfg = ShortcutsConfig::default();
    let dup = ParsedShortcut::parse("alt+\\").expect("sidebar");
    assert_eq!(
        cfg.find_duplicate(ShortcutId::Launcher, &dup),
        Some(ShortcutId::Sidebar)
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
}
