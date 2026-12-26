use core_state::{ParsedShortcut, ShortcutId, ShortcutsConfig};

pub(super) const MOD_ALT_BITS: u32 = 0x0001;
pub(super) const MOD_CONTROL_BITS: u32 = 0x0002;
pub(super) const MOD_SHIFT_BITS: u32 = 0x0004;
pub(super) const MOD_WIN_BITS: u32 = 0x0008;
pub(super) const MOD_NOREPEAT_BITS: u32 = 0x4000;

pub(super) const VK_SPACE_BITS: u32 = 0x0020;
pub(super) const VK_OEM_5_BITS: u32 = 0x00DC;
pub(super) const VK_T_BITS: u32 = 0x0054;

/// Global hotkey keystroke descriptor (`RegisterHotKey` modifiers + virtual key).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeySpec {
    pub modifiers: u32,
    pub virtual_key: u32,
}

impl HotkeySpec {
    /// Global shortcut `Alt + Space` (`MOD_ALT | MOD_NOREPEAT`) for `launcher_win`.
    pub const fn alt_space() -> Self {
        Self {
            modifiers: MOD_ALT_BITS | MOD_NOREPEAT_BITS,
            virtual_key: VK_SPACE_BITS,
        }
    }

    /// Global shortcut `Alt + \` (`MOD_ALT | MOD_NOREPEAT`) for `sidebar_win`.
    pub const fn alt_backslash() -> Self {
        Self {
            modifiers: MOD_ALT_BITS | MOD_NOREPEAT_BITS,
            virtual_key: VK_OEM_5_BITS,
        }
    }

    /// Global shortcut `Win + Ctrl + T` (`MOD_WIN | MOD_CONTROL | MOD_NOREPEAT`) for pinning.
    pub const fn win_ctrl_t() -> Self {
        Self {
            modifiers: MOD_WIN_BITS | MOD_CONTROL_BITS | MOD_NOREPEAT_BITS,
            virtual_key: VK_T_BITS,
        }
    }

    /// Converts a validated [`ParsedShortcut`] into a Win32 `RegisterHotKey` spec.
    pub fn from_parsed(parsed: &ParsedShortcut) -> Result<Self, String> {
        let mut modifiers = MOD_NOREPEAT_BITS;
        if parsed.alt {
            modifiers |= MOD_ALT_BITS;
        }
        if parsed.ctrl {
            modifiers |= MOD_CONTROL_BITS;
        }
        if parsed.shift {
            modifiers |= MOD_SHIFT_BITS;
        }
        if parsed.win {
            modifiers |= MOD_WIN_BITS;
        }
        let virtual_key = key_name_to_vk(&parsed.key)
            .ok_or_else(|| format!("不支持映射到 Windows 虚拟键：{}", parsed.key))?;
        Ok(Self {
            modifiers,
            virtual_key,
        })
    }

    /// Parses a shortcut string (e.g. `"Ctrl+Shift+K"`) into a [`HotkeySpec`].
    pub fn from_shortcut_str(raw: &str) -> Result<Self, String> {
        let parsed = ParsedShortcut::parse(raw)?;
        Self::from_parsed(&parsed)
    }
}

/// Converts all configured shortcuts into validated optional [`HotkeySpec`] entries and checks duplicates.
pub(super) fn resolve_all_specs(
    shortcuts: &ShortcutsConfig,
) -> Result<[Option<HotkeySpec>; ShortcutId::COUNT], String> {
    let mut specs = Vec::with_capacity(ShortcutId::COUNT);
    for id in ShortcutId::ALL {
        let spec = match shortcuts.parsed(id) {
            Some(parsed) => Some(HotkeySpec::from_parsed(&parsed)?),
            None => None,
        };
        specs.push(spec);
    }
    let specs: [Option<HotkeySpec>; ShortcutId::COUNT] = specs
        .try_into()
        .expect("ShortcutId::ALL length matches ShortcutId::COUNT");

    for (i, spec_i) in specs.iter().enumerate() {
        let Some(spec_i) = *spec_i else {
            continue;
        };
        for (j, spec_j) in specs.iter().enumerate().skip(i + 1) {
            if *spec_j == Some(spec_i) {
                return Err(format!(
                    "「{}」与「{}」快捷键重复",
                    ShortcutId::ALL[i].label(),
                    ShortcutId::ALL[j].label()
                ));
            }
        }
    }
    Ok(specs)
}

/// Resolves each shortcut independently for thread startup, preserving explicitly cleared slots
/// (`None`) and falling back per-slot to factory defaults only when a non-empty value cannot map.
pub(super) fn resolve_startup_specs(
    shortcuts: &ShortcutsConfig,
) -> [Option<HotkeySpec>; ShortcutId::COUNT] {
    std::array::from_fn(|idx| {
        let id = ShortcutId::ALL[idx];
        let parsed = shortcuts.parsed(id)?;
        Some(HotkeySpec::from_parsed(&parsed).unwrap_or_else(|_| {
            HotkeySpec::from_shortcut_str(id.default_shortcut())
                .expect("factory default shortcut must map to a valid Win32 VK")
        }))
    })
}

fn key_name_to_vk(key: &str) -> Option<u32> {
    if key.len() == 1 {
        let byte = key.as_bytes()[0];
        if byte.is_ascii_uppercase() || byte.is_ascii_digit() {
            return Some(u32::from(byte));
        }
        return match byte {
            b'\\' => Some(VK_OEM_5_BITS),
            b'/' => Some(0xBF),
            b'-' => Some(0xBD),
            b'=' => Some(0xBB),
            b'[' => Some(0xDB),
            b']' => Some(0xDD),
            b';' => Some(0xBA),
            b'\'' => Some(0xDE),
            b',' => Some(0xBC),
            b'.' => Some(0xBE),
            b'`' => Some(0xC0),
            _ => None,
        };
    }

    if let Some(rest) = key.strip_prefix('F')
        && let Ok(num) = rest.parse::<u32>()
        && (1..=12).contains(&num)
    {
        return Some(0x6F + num);
    }

    match key {
        "Space" => Some(VK_SPACE_BITS),
        "Tab" => Some(0x09),
        "Enter" => Some(0x0D),
        "Backspace" => Some(0x08),
        "Insert" => Some(0x2D),
        "Delete" => Some(0x2E),
        "Home" => Some(0x24),
        "End" => Some(0x23),
        "PageUp" => Some(0x21),
        "PageDown" => Some(0x22),
        "Left" => Some(0x25),
        "Up" => Some(0x26),
        "Right" => Some(0x27),
        "Down" => Some(0x28),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../../../tests/win_platform/hotkey_keys_tests.rs"]
mod tests;
