mod agent_actions;
mod agent_card;
mod components;
mod features_page;
mod general_page;
mod hover_page;
mod pet_card;
mod shortcut_actions;
mod shortcuts_page;
mod sidebar_nav;

use std::time::Duration;

use agent_status::AgentHookInfo;

use core_state::{
    AppCommand, AppConfig, AvoidMode, CLIPBOARD_MAX_IMAGE_CACHE_MB, CLIPBOARD_MAX_ITEMS,
    CLIPBOARD_MIN_IMAGE_CACHE_MB, CLIPBOARD_MIN_ITEMS, EventBus, EventRecvError, IdleMode,
    ShortcutId, StateEvent, UI_SCALE_MAX_TENTHS, UI_SCALE_MIN_TENTHS, UiScale, default_data_dir,
};
use gpui_kit::base::StepAction;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::select::{SelectEvent, SelectItem, SelectState};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, IndexPath, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, AsyncApp, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, actions,
};
use lyrics::LyricCache;

use crate::state::AppRuntime;
use components::{path_size_bytes, window_header_bar};

const SETTINGS_KEY_CONTEXT: &str = "Settings";
const TOAST_DURATION: Duration = Duration::from_millis(2400);

actions!(settings, [CloseSettingsWindow]);

/// Registers keyboard shortcuts scoped to `settings_win` (`Esc` to close).
pub(crate) fn init_keybindings(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "escape",
        CloseSettingsWindow,
        Some(SETTINGS_KEY_CONTEXT),
    )]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SettingsPage {
    #[default]
    General,
    Features,
    Hover,
    Shortcuts,
}

impl SettingsPage {
    const ALL: [Self; 4] = [Self::General, Self::Features, Self::Hover, Self::Shortcuts];

    const fn label(self) -> &'static str {
        match self {
            Self::General => "常规与外观",
            Self::Features => "功能模块",
            Self::Hover => "刘海快捷栏",
            Self::Shortcuts => "快捷键与数据",
        }
    }

    const fn icon(self) -> gpui_kit::assets::IconName {
        match self {
            Self::General => gpui_kit::assets::IconName::Settings2,
            Self::Features => gpui_kit::assets::IconName::LayoutDashboard,
            Self::Hover => gpui_kit::assets::IconName::PanelBottom,
            Self::Shortcuts => gpui_kit::assets::IconName::Keyboard,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct CacheStats {
    pub(super) everything_running: Option<bool>,
    pub(super) lyrics_count: Option<usize>,
    pub(super) lyrics_bytes: u64,
    pub(super) blackhole_count: Option<usize>,
    pub(super) blackhole_bytes: u64,
    pub(super) sticky_note_count: Option<usize>,
    pub(super) sticky_note_bytes: u64,
    pub(super) sticker_board_count: Option<usize>,
    pub(super) sticker_board_bytes: u64,
    pub(super) clipboard_count: Option<usize>,
    pub(super) clipboard_bytes: u64,
}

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

/// Independent centered Settings Center window view (`settings_win`).
pub(crate) struct SettingsWindow {
    config: AppConfig,
    event_bus: EventBus,
    focus_handle: FocusHandle,
    active_page: SettingsPage,
    stats: CacheStats,
    agent_hooks: Vec<AgentHookInfo>,
    agent_busy: bool,
    recording_shortcut: Option<ShortcutId>,
    shortcut_error: Option<(ShortcutId, String)>,
    avoid_mode_select: Entity<ModeSelectState<AvoidMode>>,
    idle_mode_select: Entity<ModeSelectState<IdleMode>>,
    ui_scale_input: Entity<InputState>,
    clipboard_max_items_input: Entity<InputState>,
    clipboard_image_cache_mb_input: Entity<InputState>,
    needs_sync_mode_selects: bool,
    needs_sync_scale_input: bool,
    needs_sync_clipboard_inputs: bool,
    toast: Option<(bool, String)>,
    _subscriptions: Vec<Subscription>,
    _event_task: Task<()>,
    _stats_task: Option<Task<()>>,
    _agent_task: Option<Task<()>>,
    _toast_task: Option<Task<()>>,
}

impl SettingsWindow {
    /// Initializes `SettingsWindow` from `AppRuntime` and binds numeric config inputs.
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (config, event_bus) = {
            let runtime = cx.global::<AppRuntime>();
            (runtime.state().config().clone(), runtime.event_bus())
        };
        let initial_scale = config.ui_scale().format_value();
        let initial_items = config.features().clipboard_max_items();
        let initial_mb = config.features().clipboard_image_cache_mb();

        let avoid_mode_select = build_mode_select(
            &AvoidMode::ALL,
            config.avoid_mode(),
            AvoidMode::label,
            window,
            cx,
        );
        let idle_mode_select = build_mode_select(
            &IdleMode::ALL,
            config.idle_mode(),
            IdleMode::label,
            window,
            cx,
        );
        let ui_scale_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(initial_scale)
                .min(f64::from(UI_SCALE_MIN_TENTHS) / 10.0)
                .max(f64::from(UI_SCALE_MAX_TENTHS) / 10.0)
                .step(0.1)
        });
        let clipboard_max_items_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(initial_items.to_string())
                .min(CLIPBOARD_MIN_ITEMS as f64)
                .max(CLIPBOARD_MAX_ITEMS as f64)
                .step(1.0)
        });
        let clipboard_image_cache_mb_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(initial_mb.to_string())
                .min(CLIPBOARD_MIN_IMAGE_CACHE_MB as f64)
                .max(CLIPBOARD_MAX_IMAGE_CACHE_MB as f64)
                .step(1.0)
        });

        let avoid_sub = cx.subscribe_in(
            &avoid_mode_select,
            window,
            |view, _, event: &SelectEvent<Vec<ModeOption<AvoidMode>>>, _, _| {
                if let SelectEvent::Confirm(Some(mode)) = event
                    && *mode != view.config.avoid_mode()
                {
                    dispatch_command(&view.event_bus, AppCommand::SetAvoidMode(*mode));
                }
            },
        );
        let idle_sub = cx.subscribe_in(
            &idle_mode_select,
            window,
            |view, _, event: &SelectEvent<Vec<ModeOption<IdleMode>>>, _, _| {
                if let SelectEvent::Confirm(Some(mode)) = event
                    && *mode != view.config.idle_mode()
                {
                    dispatch_command(&view.event_bus, AppCommand::SetIdleMode(*mode));
                }
            },
        );
        let scale_sub = cx.subscribe_in(
            &ui_scale_input,
            window,
            |view, state, event, window, cx| match event {
                InputEvent::Change => {
                    sanitize_decimal_only(state, window, cx);
                }
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    view.commit_ui_scale(window, cx);
                }
                _ => {}
            },
        );
        let items_sub = cx.subscribe_in(
            &clipboard_max_items_input,
            window,
            |view, state, event, window, cx| match event {
                InputEvent::Change => {
                    sanitize_digits_only(state, window, cx);
                    if !state.read(cx).focus_handle(cx).is_focused(window) {
                        view.commit_clipboard_max_items(window, cx);
                    }
                }
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    view.commit_clipboard_max_items(window, cx);
                }
                _ => {}
            },
        );
        let mb_sub = cx.subscribe_in(
            &clipboard_image_cache_mb_input,
            window,
            |view, state, event, window, cx| match event {
                InputEvent::Change => {
                    sanitize_digits_only(state, window, cx);
                    if !state.read(cx).focus_handle(cx).is_focused(window) {
                        view.commit_clipboard_image_cache_mb(window, cx);
                    }
                }
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    view.commit_clipboard_image_cache_mb(window, cx);
                }
                _ => {}
            },
        );

        let event_task = Self::spawn_event_listener(&event_bus, cx);
        Self {
            config,
            event_bus,
            focus_handle: cx.focus_handle(),
            active_page: SettingsPage::General,
            stats: CacheStats::default(),
            agent_hooks: Vec::new(),
            agent_busy: false,
            recording_shortcut: None,
            shortcut_error: None,
            avoid_mode_select,
            idle_mode_select,
            ui_scale_input,
            clipboard_max_items_input,
            clipboard_image_cache_mb_input,
            needs_sync_mode_selects: false,
            needs_sync_scale_input: false,
            needs_sync_clipboard_inputs: false,
            toast: None,
            _subscriptions: vec![avoid_sub, idle_sub, scale_sub, items_sub, mb_sub],
            _event_task: event_task,
            _stats_task: None,
            _agent_task: None,
            _toast_task: None,
        }
    }

    fn sync_mode_selects(&self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn sync_scale_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        let scale_str = self.config.ui_scale().format_value();
        if self.ui_scale_input.read(cx).value().as_ref() != scale_str {
            self.ui_scale_input
                .update(cx, |state, cx| state.set_value(scale_str, window, cx));
        }
    }

    fn sync_clipboard_limit_inputs(&self, window: &mut Window, cx: &mut Context<Self>) {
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

    /// Returns a cloned focus handle so `settings_window` can focus the view cleanly.
    pub(crate) fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Commits any in-progress numeric input edits before closing or navigating away.
    pub(crate) fn commit_pending_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_ui_scale(window, cx);
        self.commit_clipboard_max_items(window, cx);
        self.commit_clipboard_image_cache_mb(window, cx);
    }

    fn commit_ui_scale(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn step_ui_scale(&mut self, action: StepAction, window: &mut Window, cx: &mut Context<Self>) {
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

    fn commit_clipboard_max_items(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn commit_clipboard_image_cache_mb(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn refresh_stats(&mut self, cx: &mut Context<Self>) {
        let (
            lyric_cache,
            blackhole_service,
            sticky_note_service,
            sticker_board_service,
            clipboard_service,
        ) = {
            let runtime = cx.global::<AppRuntime>();
            (
                runtime.lyric_controller().and_then(|c| c.cache()),
                runtime.blackhole_service(),
                runtime.sticky_note_service(),
                runtime.sticker_board_service(),
                runtime.clipboard_service(),
            )
        };
        self.stats.everything_running = None;
        cx.notify();

        self._stats_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            let computed = cx
                .background_executor()
                .spawn(async move {
                    let everything_running = win_platform::is_everything_running();
                    let data_dir = default_data_dir();
                    let lyrics_count = Some(
                        lyric_cache
                            .and_then(|c| c.count().ok())
                            .or_else(|| LyricCache::count_default_readonly().ok())
                            .unwrap_or(0),
                    );
                    let lyrics_bytes = path_size_bytes(&data_dir.join("lyrics.db"))
                        + path_size_bytes(&data_dir.join("lyrics.db-wal"));
                    let blackhole_count = Some(
                        blackhole_service
                            .and_then(|s| s.count().ok())
                            .or_else(|| blackhole::BlackholeService::count_default_readonly().ok())
                            .unwrap_or(0),
                    );
                    let blackhole_bytes = path_size_bytes(&data_dir.join("blackhole.db"))
                        + path_size_bytes(&data_dir.join("blackhole.db-wal"));
                    let (sticky_note_count, sticky_note_bytes) =
                        match sticky_note_service.and_then(|s| s.usage().ok()) {
                            Some((c, b)) => (Some(c), b),
                            None => (Some(0), 0),
                        };
                    let (sticker_board_count, sticker_board_bytes) =
                        match sticker_board_service.and_then(|s| s.usage().ok()) {
                            Some((c, b)) => (Some(c), b),
                            None => (Some(0), 0),
                        };
                    let clipboard_count = Some(
                        clipboard_service
                            .and_then(|s| s.count().ok())
                            .or_else(|| clipboard::ClipboardService::count_default_readonly().ok())
                            .unwrap_or(0),
                    );
                    let clipboard_bytes = path_size_bytes(&data_dir.join("clipboard.db"))
                        + path_size_bytes(&data_dir.join("clipboard.db-wal"))
                        + path_size_bytes(&data_dir.join("clipboard_images"));
                    CacheStats {
                        everything_running: Some(everything_running),
                        lyrics_count,
                        lyrics_bytes,
                        blackhole_count,
                        blackhole_bytes,
                        sticky_note_count,
                        sticky_note_bytes,
                        sticker_board_count,
                        sticker_board_bytes,
                        clipboard_count,
                        clipboard_bytes,
                    }
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                view.stats = computed;
                cx.notify();
            });
        }));
    }

    fn show_toast(&mut self, is_error: bool, message: String, cx: &mut Context<Self>) {
        self.toast = Some((is_error, message));
        cx.notify();
        self._toast_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            cx.background_executor().timer(TOAST_DURATION).await;
            let _ = this.update(cx, |view, cx| {
                view.toast = None;
                cx.notify();
            });
        }));
    }

    fn spawn_event_listener(event_bus: &EventBus, cx: &mut Context<Self>) -> Task<()> {
        let mut rx = event_bus.subscribe();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            loop {
                match rx.recv().await {
                    Ok(StateEvent::ConfigChanged(next)) => {
                        if this
                            .update(cx, |view, cx| {
                                let mode_changed = view.config.avoid_mode() != next.avoid_mode()
                                    || view.config.idle_mode() != next.idle_mode();
                                let scale_changed = view.config.ui_scale() != next.ui_scale();
                                let limits_changed = view.config.features().clipboard_max_items()
                                    != next.features().clipboard_max_items()
                                    || view.config.features().clipboard_image_cache_mb()
                                        != next.features().clipboard_image_cache_mb();
                                let agent_changed = view.config.features().agent_status()
                                    != next.features().agent_status()
                                    || view.config.agent().port() != next.agent().port();
                                view.config = next;
                                if mode_changed {
                                    view.needs_sync_mode_selects = true;
                                }
                                if scale_changed {
                                    view.needs_sync_scale_input = true;
                                }
                                if limits_changed {
                                    view.needs_sync_clipboard_inputs = true;
                                }
                                if agent_changed && view.active_page == SettingsPage::Features {
                                    view.refresh_agent_hooks(cx);
                                }
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(StateEvent::SettingsToast { is_error, message }) => {
                        if this
                            .update(cx, |view, cx| {
                                view.show_toast(is_error, message, cx);
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(StateEvent::ClipboardHistoryChanged)
                    | Ok(StateEvent::LyricsCacheChanged)
                    | Ok(StateEvent::BlackholeCountChanged(_))
                    | Ok(StateEvent::StickyNotesChanged)
                    | Ok(StateEvent::StickerBoardChanged)
                    | Ok(StateEvent::ServicesChanged) => {
                        if this
                            .update(cx, |view, cx| {
                                if view.active_page == SettingsPage::Features {
                                    view.refresh_stats(cx);
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(EventRecvError::Lagged(skipped)) => {
                        tracing::warn!(skipped, "[settings] EventBus lagged; resyncing config");
                        if this
                            .update(cx, |view, cx| {
                                view.config = cx.global::<AppRuntime>().state().config().clone();
                                view.needs_sync_mode_selects = true;
                                view.needs_sync_scale_input = true;
                                view.needs_sync_clipboard_inputs = true;
                                if view.active_page == SettingsPage::Features {
                                    view.refresh_stats(cx);
                                    view.refresh_agent_hooks(cx);
                                }
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(StateEvent::QuitRequested) | Err(EventRecvError::Closed) => break,
                    Ok(_) => {}
                }
            }
        })
    }
}

pub(super) fn dispatch_command(event_bus: &EventBus, cmd: AppCommand) {
    if let Err(err) = event_bus.send_command(cmd) {
        tracing::warn!(?err, "[settings] failed to dispatch command");
    }
}

fn build_mode_select<T: Copy + PartialEq + 'static>(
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

fn sanitize_decimal_only(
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

fn sanitize_digits_only(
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

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.needs_sync_mode_selects {
            self.needs_sync_mode_selects = false;
            self.sync_mode_selects(window, cx);
        }
        if self.needs_sync_scale_input {
            self.needs_sync_scale_input = false;
            self.sync_scale_input(window, cx);
        }
        if self.needs_sync_clipboard_inputs {
            self.needs_sync_clipboard_inputs = false;
            self.sync_clipboard_limit_inputs(window, cx);
        }
        let nav_entity = cx.entity();
        let nav = sidebar_nav::render_sidebar_nav(
            self.active_page,
            move |page, window, app_cx| {
                nav_entity.update(app_cx, |this, cx| {
                    if this.active_page != page {
                        this.commit_pending_inputs(window, cx);
                        this.cancel_shortcut_recording(cx);
                    }
                    this.active_page = page;
                    if page == SettingsPage::Features {
                        this.refresh_stats(cx);
                        this.refresh_agent_hooks(cx);
                    }
                    cx.notify();
                });
            },
            cx,
        );

        let content_inner = match self.active_page {
            SettingsPage::General => {
                let scale_entity = cx.entity();
                general_page::render_general_page(
                    &self.config,
                    &self.avoid_mode_select,
                    &self.idle_mode_select,
                    &self.ui_scale_input,
                    move |action, window, app_cx| {
                        scale_entity.update(app_cx, |view, cx| {
                            view.step_ui_scale(action, window, cx);
                        });
                    },
                    &self.event_bus,
                    window,
                    cx,
                )
                .into_any_element()
            }
            SettingsPage::Features => features_page::render_features_page(
                &self.config,
                &self.stats,
                &self.agent_hooks,
                self.agent_busy,
                &self.clipboard_max_items_input,
                &self.clipboard_image_cache_mb_input,
                &self.event_bus,
                {
                    let handle = cx.entity();
                    move |app_cx| {
                        handle.update(app_cx, |view, cx| view.refresh_stats(cx));
                    }
                },
                self.agent_hook_callbacks(cx),
                cx,
            )
            .into_any_element(),
            SettingsPage::Hover => {
                hover_page::render_hover_page(&self.config, &self.event_bus, cx).into_any_element()
            }
            SettingsPage::Shortcuts => shortcuts_page::render_shortcuts_page(
                &self.config,
                self.recording_shortcut,
                self.shortcut_error
                    .as_ref()
                    .map(|(id, msg)| (*id, msg.as_str())),
                &self.event_bus,
                self.shortcut_page_callbacks(cx),
                cx,
            )
            .into_any_element(),
        };

        let scroll_body = v_flex()
            .id("settings-scroll-body")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .px_6()
            .pt_1()
            .pb_5()
            .gap_4()
            .child(content_inner);

        let toast_banner = self.toast.as_ref().map(|(is_error, message)| {
            let (icon, color) = if *is_error {
                (IconName::CircleAlert, cx.theme().danger)
            } else {
                (IconName::CircleCheck, cx.theme().success)
            };
            gpui_kit::div()
                .w_full()
                .flex_shrink_0()
                .px_6()
                .pb_3()
                .pt_1()
                .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded(cx.theme().radius)
                    .bg(color.opacity(0.12))
                    .border_1()
                    .border_color(color.opacity(0.3))
                    .text_xs()
                    .text_color(color)
                    .child(Icon::new(icon).size_4().text_color(color))
                    .child(message.clone()),
            )
        });

        let close_bus = self.event_bus.clone();
        let mut content = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(if cx.theme().is_dark() {
                cx.theme().background
            } else {
                gpui_kit::rgba(0xF9F9_F9FF).into()
            })
            .child(window_header_bar(
                move || dispatch_command(&close_bus, AppCommand::CloseSettings),
                cx,
            ))
            .child(scroll_body);
        if let Some(banner) = toast_banner {
            content = content.child(banner);
        }

        h_flex()
            .size_full()
            .overflow_hidden()
            .key_context(SETTINGS_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_shortcut_key_down))
            .on_action(cx.listener(|this, _: &CloseSettingsWindow, _, cx| {
                if this.is_recording_shortcut() {
                    this.cancel_shortcut_recording(cx);
                } else {
                    dispatch_command(&this.event_bus, AppCommand::CloseSettings);
                }
            }))
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(nav)
            .child(content)
    }
}
