use core_state::{
    AppCommand, CLIPBOARD_MAX_IMAGE_CACHE_MB, CLIPBOARD_MAX_ITEMS, CLIPBOARD_MIN_IMAGE_CACHE_MB,
    CLIPBOARD_MIN_ITEMS, UiScale,
};
use gpui_kit::base::StepAction;
use gpui_kit::component::IndexPath;
use gpui_kit::component::input::InputState;
use gpui_kit::component::select::{SelectItem, SelectState};
use gpui_kit::{AppContext as _, Context, Entity, SharedString, Window};

use super::{SettingsWindow, dispatch_command};

/// Typed option entry backing settings mode dropdown selectors.
#[derive(Clone)]
pub(super) struct ModeOption<T: Copy + PartialEq + 'static> {
    value: T,
    label: &'static str,
}

impl<T: Copy + PartialEq + 'static> SelectItem for ModeOption<T> {
    type Value = T;

    fn title(&self) -> SharedString {
        SharedString::from(self.label)
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }
}

pub(super) type ModeSelectState<T> = SelectState<Vec<ModeOption<T>>>;

impl SettingsWindow {
    pub(super) fn sync_mode_selects(&self, window: &mut Window, cx: &mut Context<Self>) {
        let avoid = self.config.avoid_mode();
        if self.avoid_mode_select.read(cx).selected_value() != Some(&avoid) {
            self.avoid_mode_select
                .update(cx, |state, cx| state.set_selected_value(&avoid, window, cx));
        }
        let idle = self.config.idle_mode();
        if self.idle_mode_select.read(cx).selected_value() != Some(&idle) {
            self.idle_mode_select
                .update(cx, |state, cx| state.set_selected_value(&idle, window, cx));
        }
    }

    pub(super) fn sync_scale_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        let scale_str = self.config.ui_scale().format_value();
        if self.ui_scale_input.read(cx).value().as_ref() != scale_str {
            self.ui_scale_input
                .update(cx, |state, cx| state.set_value(scale_str, window, cx));
        }
    }

    pub(super) fn sync_clipboard_limit_inputs(&self, window: &mut Window, cx: &mut Context<Self>) {
        let items_str = self.config.features().clipboard_max_items().to_string();
        if self.clipboard_max_items_input.read(cx).value().as_ref() != items_str {
            self.clipboard_max_items_input
                .update(cx, |state, cx| state.set_value(items_str, window, cx));
        }
        let mb_str = self
            .config
            .features()
            .clipboard_image_cache_mb()
            .to_string();
        if self
            .clipboard_image_cache_mb_input
            .read(cx)
            .value()
            .as_ref()
            != mb_str
        {
            self.clipboard_image_cache_mb_input
                .update(cx, |state, cx| state.set_value(mb_str, window, cx));
        }
    }

    /// Commits any in-progress numeric input edits before closing or navigating away.
    pub(crate) fn commit_pending_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_ui_scale(window, cx);
        self.commit_clipboard_max_items(window, cx);
        self.commit_clipboard_image_cache_mb(window, cx);
    }

    pub(super) fn commit_ui_scale(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.config.ui_scale();
        let raw = self.ui_scale_input.read(cx).value().to_string();
        let trimmed = raw.trim();
        let target = if trimmed.is_empty() {
            current
        } else {
            trimmed
                .parse::<f32>()
                .map(UiScale::from_factor)
                .unwrap_or(current)
        };
        let normalized = target.format_value();
        if raw != normalized {
            self.ui_scale_input
                .update(cx, |s, cx| s.set_value(normalized, window, cx));
        }
        if target != current {
            dispatch_command(&self.event_bus, AppCommand::SetUiScale(target));
        }
    }

    pub(super) fn step_ui_scale(
        &mut self,
        action: StepAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let base = self
            .ui_scale_input
            .read(cx)
            .value()
            .trim()
            .parse::<f32>()
            .map(UiScale::from_factor)
            .unwrap_or_else(|_| self.config.ui_scale());
        let next = match action {
            StepAction::Increment => base.increment(),
            StepAction::Decrement => base.decrement(),
        };
        let next_str = next.format_value();
        self.ui_scale_input.update(cx, |state, cx| {
            state.focus(window, cx);
            if state.value().as_ref() != next_str {
                state.set_value(next_str, window, cx);
            }
        });
        if next != self.config.ui_scale() {
            dispatch_command(&self.event_bus, AppCommand::SetUiScale(next));
        }
    }

    pub(super) fn commit_clipboard_max_items(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.config.features().clipboard_max_items() as u64;
        if let Some(next) = commit_bounded_u64_input(
            &self.clipboard_max_items_input,
            current,
            CLIPBOARD_MIN_ITEMS as u64,
            CLIPBOARD_MAX_ITEMS as u64,
            window,
            cx,
        ) {
            dispatch_command(
                &self.event_bus,
                AppCommand::SetClipboardMaxItems(next as usize),
            );
        }
    }

    pub(super) fn commit_clipboard_image_cache_mb(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.config.features().clipboard_image_cache_mb();
        if let Some(next) = commit_bounded_u64_input(
            &self.clipboard_image_cache_mb_input,
            current,
            CLIPBOARD_MIN_IMAGE_CACHE_MB,
            CLIPBOARD_MAX_IMAGE_CACHE_MB,
            window,
            cx,
        ) {
            dispatch_command(&self.event_bus, AppCommand::SetClipboardImageCacheMb(next));
        }
    }
}

pub(super) fn build_mode_select<T: Copy + PartialEq + 'static>(
    items: &[T],
    active: T,
    label_of: impl Fn(T) -> &'static str,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Entity<ModeSelectState<T>> {
    let selected_index = items
        .iter()
        .position(|item| *item == active)
        .map(IndexPath::new);
    let options: Vec<ModeOption<T>> = items
        .iter()
        .copied()
        .map(|value| ModeOption {
            value,
            label: label_of(value),
        })
        .collect();
    cx.new(|cx| SelectState::new(options, selected_index, window, cx))
}

pub(super) fn sanitize_decimal_only(
    state: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) {
    let raw = state.read(cx).value().to_string();
    let mut seen_dot = false;
    let mut sanitized = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_digit() {
            sanitized.push(ch);
        } else if ch == '.' && !seen_dot {
            seen_dot = true;
            sanitized.push(ch);
        }
    }
    if sanitized != raw {
        state.update(cx, |s, cx| s.set_value(sanitized, window, cx));
    }
}

pub(super) fn sanitize_digits_only(
    state: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) {
    let raw = state.read(cx).value().to_string();
    if raw.chars().all(|c| c.is_ascii_digit()) {
        return;
    }
    let sanitized: String = raw.chars().filter(char::is_ascii_digit).collect();
    if sanitized != raw {
        state.update(cx, |s, cx| s.set_value(sanitized, window, cx));
    }
}

fn commit_bounded_u64_input(
    state: &Entity<InputState>,
    current: u64,
    min: u64,
    max: u64,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Option<u64> {
    let raw = state.read(cx).value().to_string();
    let trimmed = raw.trim();
    let fallback = current.clamp(min, max);
    let clamped = if trimmed.is_empty() {
        fallback
    } else {
        let digits: String = trimmed.chars().filter(char::is_ascii_digit).collect();
        digits
            .parse::<u64>()
            .map(|n| n.clamp(min, max))
            .unwrap_or(fallback)
    };
    let normalized = clamped.to_string();
    if raw != normalized {
        state.update(cx, |s, cx| s.set_value(normalized, window, cx));
    }
    (clamped != current).then_some(clamped)
}
