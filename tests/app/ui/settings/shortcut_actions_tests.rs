use core_state::ParsedShortcut;
use gpui_kit::{Keystroke, Modifiers};

use super::compose_shortcut_from_keystroke;

fn ks(modifiers: Modifiers, key: &str) -> Keystroke {
    Keystroke {
        modifiers,
        key: key.to_owned(),
        key_char: None,
    }
}

#[test]
fn recovers_shift_and_digit_when_windows_gpui_folds_shift_into_symbol() {
    // GPUI on Windows delivers `Alt+Shift+2` / `Ctrl+Shift+2` as `key = "@", modifiers.shift = false`.
    let cases = [
        ("!", "1"),
        ("@", "2"),
        ("#", "3"),
        ("$", "4"),
        ("%", "5"),
        ("^", "6"),
        ("&", "7"),
        ("*", "8"),
        ("(", "9"),
        (")", "0"),
    ];
    for (symbol, digit) in cases {
        let composed = compose_shortcut_from_keystroke(&ks(Modifiers::alt(), symbol))
            .expect("shifted digit produces shortcut");
        let parsed = ParsedShortcut::parse(&composed).expect("valid shortcut");
        assert_eq!(parsed.to_canonical_string(), format!("Alt+Shift+{digit}"));
    }

    // Bare Shift+2 folded into "@" with no modifiers still restores Shift+2
    let shift_only =
        compose_shortcut_from_keystroke(&ks(Modifiers::none(), "@")).expect("shift+2");
    assert_eq!(
        ParsedShortcut::parse(&shift_only)
            .expect("valid shift+2")
            .to_canonical_string(),
        "Shift+2"
    );

    // Explicit shift + symbol does not duplicate Shift
    let explicit_shift =
        compose_shortcut_from_keystroke(&ks(Modifiers::control_shift(), "@")).expect("ctrl+shift");
    assert_eq!(
        ParsedShortcut::parse(&explicit_shift)
            .expect("valid ctrl+shift+2")
            .to_canonical_string(),
        "Ctrl+Shift+2"
    );

    // Shifted punctuation (e.g. Ctrl+Shift+= -> "+") recovers base key cleanly
    let ctrl_plus =
        compose_shortcut_from_keystroke(&ks(Modifiers::control(), "+")).expect("ctrl+shift+=");
    assert_eq!(
        ParsedShortcut::parse(&ctrl_plus)
            .expect("valid ctrl+shift+=")
            .to_canonical_string(),
        "Ctrl+Shift+="
    );

    // Unshifted digit keeps shift = false
    let alt_2 = compose_shortcut_from_keystroke(&ks(Modifiers::alt(), "2")).expect("alt+2");
    assert_eq!(
        ParsedShortcut::parse(&alt_2)
            .expect("valid alt+2")
            .to_canonical_string(),
        "Alt+2"
    );

    // Modifier-only keystrokes are ignored
    assert_eq!(
        compose_shortcut_from_keystroke(&ks(Modifiers::shift(), "shift")),
        None
    );
}
