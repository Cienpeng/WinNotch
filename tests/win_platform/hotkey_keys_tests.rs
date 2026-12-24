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
fn resolve_all_specs_rejects_duplicate_shortcuts() {
    let mut cfg = ShortcutsConfig::default();
    cfg.set(ShortcutId::Sidebar, "Alt+Space").expect("set dup");
    assert!(resolve_all_specs(&cfg).is_err());
}
