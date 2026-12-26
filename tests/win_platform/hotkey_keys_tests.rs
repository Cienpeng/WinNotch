use super::*;

#[test]
fn maps_defaults_and_extended_keys_to_win32_vk() {
    assert_eq!(
        HotkeySpec::from_shortcut_str("Alt+Space").expect("alt+space"),
        HotkeySpec::alt_space()
    );
    assert_eq!(
        HotkeySpec::from_shortcut_str("Alt+\\").expect("alt+backslash"),
        HotkeySpec::alt_backslash()
    );
    assert_eq!(
        HotkeySpec::from_shortcut_str("Win+Ctrl+T").expect("win+ctrl+t"),
        HotkeySpec::win_ctrl_t()
    );

    let f12 = HotkeySpec::from_shortcut_str("Ctrl+Shift+F12").expect("ctrl+shift+f12");
    assert_eq!(
        f12.modifiers,
        MOD_CONTROL_BITS | MOD_SHIFT_BITS | MOD_NOREPEAT_BITS
    );
    assert_eq!(f12.virtual_key, 0x7B);

    let num = HotkeySpec::from_shortcut_str("Alt+5").expect("alt+5");
    assert_eq!(num.virtual_key, u32::from(b'5'));

    let left = HotkeySpec::from_shortcut_str("Ctrl+Left").expect("ctrl+left");
    assert_eq!(left.virtual_key, 0x25);
}

#[test]
fn resolve_all_specs_handles_defaults_cleared_slots_and_rejects_duplicate_shortcuts() {
    let defaults = ShortcutsConfig::default();
    let specs = resolve_all_specs(&defaults).expect("all factory defaults are distinct and valid");
    assert_eq!(specs.len(), ShortcutId::COUNT);
    assert!(specs.iter().all(Option::is_some));

    let mut cleared = ShortcutsConfig::default();
    assert!(cleared.clear(ShortcutId::SidebarBlackhole));
    assert!(cleared.clear(ShortcutId::SidebarClipboard));
    let cleared_specs = resolve_all_specs(&cleared).expect("multiple cleared slots do not collide");
    assert_eq!(cleared_specs[3], None);
    assert_eq!(cleared_specs[4], None);
    assert!(cleared_specs[0].is_some());

    let mut cfg = ShortcutsConfig::default();
    cfg.set(ShortcutId::Sidebar, "Alt+Space").expect("set dup");
    assert!(resolve_all_specs(&cfg).is_err());

    let mut tab_dup = ShortcutsConfig::default();
    tab_dup
        .set(ShortcutId::SidebarFileLock, "Alt+Shift+1")
        .expect("set tab dup");
    assert!(resolve_all_specs(&tab_dup).is_err());
}

#[test]
fn hotkey_bindings_follow_individual_sidebar_feature_toggles() {
    use crate::HotkeyBindings;
    use core_state::{FeatureId, FeatureToggles};

    let features = FeatureToggles::new()
        .with_enabled(FeatureId::Blackhole, false)
        .with_enabled(FeatureId::FileLock, false);
    let bindings = HotkeyBindings::from_features(&features);
    assert!(bindings.sidebar);
    assert!(!bindings.sidebar_blackhole);
    assert!(bindings.sidebar_clipboard);
    assert!(bindings.sidebar_sticky_note);
    assert!(!bindings.sidebar_file_lock);
    assert!(bindings.sidebar_sticker_board);
}
