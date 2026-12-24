use core_state::{AppCommand, ParsedShortcut, ShortcutId, ShortcutsConfig};
use gpui_kit::{Context, KeyDownEvent, Window};

use super::SettingsWindow;
use super::dispatch_command;
use super::shortcuts_page::ShortcutPageCallbacks;

impl SettingsWindow {
    /// Builds UI callbacks binding `shortcuts_page` controls to `SettingsWindow`.
    pub(super) fn shortcut_page_callbacks(&self, cx: &Context<Self>) -> ShortcutPageCallbacks {
        let h_record = cx.entity();
        let h_reset = cx.entity();
        ShortcutPageCallbacks {
            on_start_record: Box::new(move |id, window, app_cx| {
                h_record.update(app_cx, |view, cx| {
                    view.start_shortcut_recording(id, window, cx);
                });
            }),
            on_reset_shortcuts: Box::new(move |app_cx| {
                h_reset.update(app_cx, |view, cx| {
                    view.reset_shortcuts_to_default(cx);
                });
            }),
        }
    }

    /// Returns whether any shortcut row is currently capturing a keystroke.
    pub(super) const fn is_recording_shortcut(&self) -> bool {
        self.recording_shortcut.is_some()
    }

    /// Enters shortcut recording mode for `id`, suspending global OS hotkeys immediately.
    pub(super) fn start_shortcut_recording(
        &mut self,
        id: ShortcutId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_recording = self.recording_shortcut.is_some();
        self.recording_shortcut = Some(id);
        self.shortcut_error = None;
        if !was_recording {
            dispatch_command(&self.event_bus, AppCommand::SuspendHotkeys);
        }
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    /// Exits recording mode (if active) and resumes global OS hotkeys.
    pub(super) fn cancel_shortcut_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording_shortcut.take().is_none() {
            return;
        }
        self.shortcut_error = None;
        dispatch_command(&self.event_bus, AppCommand::ResumeHotkeys);
        cx.notify();
    }

    /// Resets only the global shortcuts section to factory defaults and re-registers hotkeys.
    pub(super) fn reset_shortcuts_to_default(&mut self, cx: &mut Context<Self>) {
        self.recording_shortcut = None;
        self.shortcut_error = None;
        dispatch_command(
            &self.event_bus,
            AppCommand::ApplyShortcuts {
                shortcuts: ShortcutsConfig::default(),
                is_reset: true,
            },
        );
        cx.notify();
    }

    /// Intercepts keyboard input while recording a global shortcut.
    pub(super) fn handle_shortcut_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target_id) = self.recording_shortcut else {
            return;
        };
        cx.stop_propagation();

        let ks = &event.keystroke;
        let raw_key = ks.key.trim();
        let lower = raw_key.to_ascii_lowercase();

        if matches!(
            lower.as_str(),
            "control"
                | "ctrl"
                | "alt"
                | "option"
                | "shift"
                | "platform"
                | "super"
                | "meta"
                | "win"
                | "capslock"
                | "numlock"
                | "scrolllock"
        ) {
            return;
        }

        if lower == "escape" || lower == "esc" {
            self.cancel_shortcut_recording(cx);
            return;
        }

        let mut parts = Vec::with_capacity(5);
        if ks.modifiers.platform {
            parts.push("Win");
        }
        if ks.modifiers.control {
            parts.push("Ctrl");
        }
        if ks.modifiers.alt {
            parts.push("Alt");
        }
        if ks.modifiers.shift {
            parts.push("Shift");
        }
        parts.push(raw_key);
        let composed = parts.join("+");

        let parsed = match ParsedShortcut::parse(&composed) {
            Ok(p) => p,
            Err(msg) => {
                self.shortcut_error = Some((target_id, msg));
                cx.notify();
                return;
            }
        };

        if let Some(dup) = self.config.shortcuts().find_duplicate(target_id, &parsed) {
            self.shortcut_error = Some((target_id, format!("与「{}」快捷键重复", dup.label())));
            cx.notify();
            return;
        }

        let mut next = self.config.shortcuts().clone();
        let changed = match next.set(target_id, &parsed.to_canonical_string()) {
            Ok(changed) => changed,
            Err(msg) => {
                self.shortcut_error = Some((target_id, msg));
                cx.notify();
                return;
            }
        };

        if !changed {
            self.cancel_shortcut_recording(cx);
            return;
        }

        self.recording_shortcut = None;
        self.shortcut_error = None;
        dispatch_command(
            &self.event_bus,
            AppCommand::ApplyShortcuts {
                shortcuts: next,
                is_reset: false,
            },
        );
        cx.notify();
    }
}
