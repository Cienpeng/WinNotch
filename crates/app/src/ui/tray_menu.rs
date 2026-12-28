use std::time::{Duration, Instant};

#[cfg(debug_assertions)]
use core_state::NotchState;
use core_state::{
    AppCommand, AppConfig, AvoidMode, EventBus, EventRecvError, IdleMode, ShortcutId, StateEvent,
    UiScale,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AsyncApp, BoxShadow, Context, FocusHandle, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, KeyBinding, MouseButton, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
    actions, div, point, px, rgba, transparent_black,
};
use win_platform::{PlatformWindowHandle, PopupDismissTracker, TrayMenuLayout};

use crate::state::AppRuntime;

const TRAY_MENU_KEY_CONTEXT: &str = "TrayMenu";
const BLUR_HIDE_GRACE: Duration = Duration::from_millis(80);
const DISMISS_POLL_INTERVAL: Duration = Duration::from_millis(16);

/// Logical width of the main rounded white tray popup card.
pub(crate) const TRAY_MENU_MAIN_WIDTH: f32 = 236.0;
/// Logical width of the cascading rounded white submenu card.
#[cfg(debug_assertions)]
pub(crate) const TRAY_MENU_SUBMENU_WIDTH: f32 = 220.0;
/// Logical width of the cascading rounded white submenu card.
#[cfg(not(debug_assertions))]
pub(crate) const TRAY_MENU_SUBMENU_WIDTH: f32 = 164.0;
/// Gap between the main card and an open cascading submenu card.
pub(crate) const TRAY_MENU_SUBMENU_GAP: f32 = 6.0;
/// Transparent shadow clearance around the tray popup cards.
pub(crate) const TRAY_MENU_SHADOW_PAD_X: f32 = 20.0;
pub(crate) const TRAY_MENU_SHADOW_PAD_TOP: f32 = 18.0;
pub(crate) const TRAY_MENU_SHADOW_PAD_BOTTOM: f32 = 24.0;
/// Logical main card height budget (`7` rows + `2` dividers in release; `+1` row in debug).
#[cfg(debug_assertions)]
pub(crate) const TRAY_MENU_MAIN_HEIGHT: f32 = 316.0;
#[cfg(not(debug_assertions))]
pub(crate) const TRAY_MENU_MAIN_HEIGHT: f32 = 282.0;

const ROW_HEIGHT: f32 = 32.0;
const CARD_PADDING: f32 = 6.0;
const ROW_GAP: f32 = 2.0;

// Dedicated crisp white rounded popup palette (independent of Settings/Sidebar dark mode).
const SURFACE_BG: u32 = 0xFFFF_FFFF;
const SURFACE_BORDER: u32 = 0x0F17_2A18;
const TEXT_PRIMARY: u32 = 0x1818_1BFF;
const TEXT_SECONDARY: u32 = 0x7171_7AFF;
const TEXT_DISABLED: u32 = 0xA1A1_AAFF;
const ICON_MUTED: u32 = 0x5252_5BFF;
const ROW_HOVER_BG: u32 = 0xF4F4_F5FF;
const ROW_ACTIVE_BG: u32 = 0xEEF2_FFFF;
const ACCENT_COLOR: u32 = 0x2563_EBFF;
const DIVIDER_COLOR: u32 = 0x0F17_2A12;
const STEPPER_BG: u32 = 0xF4F4_F5FF;
const STEPPER_BORDER: u32 = 0xE4E4_E7FF;
const STEPPER_HOVER_BG: u32 = 0xE4E4_E7FF;
const DANGER_TEXT: u32 = 0xDC26_26FF;
const DANGER_HOVER_BG: u32 = 0xFEE2_E2FF;

#[cfg(debug_assertions)]
const DEBUG_OVERRIDES: [Option<NotchState>; 6] = [
    None,
    Some(NotchState::Idle),
    Some(NotchState::MediaPlaying),
    Some(NotchState::MediaPaused),
    Some(NotchState::MediaExpanded),
    Some(NotchState::Hidden),
];

#[cfg(debug_assertions)]
fn debug_override_label(override_state: Option<NotchState>) -> &'static str {
    match override_state {
        None => "真实 SMTC（默认）",
        Some(NotchState::Idle) => "Mock: 待机 (Idle)",
        Some(NotchState::MediaPlaying) => "Mock: 播放中 (MediaPlaying)",
        Some(NotchState::MediaPaused) => "Mock: 已暂停 (MediaPaused)",
        Some(NotchState::MediaExpanded) => "Mock: 悬停展开 (MediaExpanded)",
        Some(NotchState::Hidden) => "Mock: 隐藏 (Hidden)",
    }
}

actions!(tray_menu, [CloseTrayMenu]);

/// Registers keyboard shortcuts scoped to `tray_menu_win` (`Esc` to close).
pub(crate) fn init_keybindings(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "escape",
        CloseTrayMenu,
        Some(TRAY_MENU_KEY_CONTEXT),
    )]);
}

/// Returns the canonical [`TrayMenuLayout`] matching `TrayMenuView` geometry.
pub(crate) const fn tray_menu_layout() -> TrayMenuLayout {
    TrayMenuLayout::new(
        TRAY_MENU_MAIN_WIDTH,
        TRAY_MENU_MAIN_HEIGHT,
        TRAY_MENU_SUBMENU_WIDTH,
        TRAY_MENU_SUBMENU_GAP,
        TRAY_MENU_SHADOW_PAD_X,
        TRAY_MENU_SHADOW_PAD_TOP,
        TRAY_MENU_SHADOW_PAD_BOTTOM,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TraySubmenu {
    Avoid,
    Idle,
    #[cfg(debug_assertions)]
    Debug,
}

impl TraySubmenu {
    fn anchor_top_px(self) -> f32 {
        let row_index = match self {
            Self::Avoid => 0,
            Self::Idle => 1,
            #[cfg(debug_assertions)]
            Self::Debug => 3,
        };
        let raw_top = (row_index as f32) * (ROW_HEIGHT + ROW_GAP);
        let item_count = match self {
            Self::Avoid => AvoidMode::ALL.len(),
            Self::Idle => IdleMode::ALL.len(),
            #[cfg(debug_assertions)]
            Self::Debug => DEBUG_OVERRIDES.len(),
        };
        let submenu_h = CARD_PADDING * 2.0
            + (item_count as f32) * 30.0
            + ((item_count.saturating_sub(1)) as f32) * 2.0;
        let max_top = (TRAY_MENU_MAIN_HEIGHT - submenu_h).max(0.0);
        raw_top.min(max_top)
    }
}

/// Custom rounded white system-tray context popup view (`tray_menu_win`).
pub(crate) struct TrayMenuView {
    config: AppConfig,
    sidebar_open: bool,
    #[cfg(debug_assertions)]
    debug_override: Option<NotchState>,
    event_bus: EventBus,
    focus_handle: FocusHandle,
    open_submenu: Option<TraySubmenu>,
    submenu_on_right: bool,
    is_visible: bool,
    shown_at: Option<Instant>,
    _activation_sub: Subscription,
    _event_task: Task<()>,
    _dismiss_watch_task: Option<Task<()>>,
}

impl TrayMenuView {
    /// Initializes `TrayMenuView` from `AppRuntime` and binds focus-loss auto-dismiss.
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (config, sidebar_open, event_bus) = {
            let runtime = cx.global::<AppRuntime>();
            let state = runtime.state();
            (
                state.config().clone(),
                state.is_sidebar_open(),
                runtime.event_bus(),
            )
        };
        #[cfg(debug_assertions)]
        let debug_override = cx.global::<AppRuntime>().state().debug_notch_override();

        let activation_sub = cx.observe_window_activation(window, |view, window, _| {
            if !window.is_window_active()
                && view.is_visible
                && view.shown_at.is_none_or(|t| t.elapsed() >= BLUR_HIDE_GRACE)
            {
                view.request_close();
            }
        });

        let event_task = Self::spawn_event_listener(&event_bus, cx);

        Self {
            config,
            sidebar_open,
            #[cfg(debug_assertions)]
            debug_override,
            event_bus,
            focus_handle: cx.focus_handle(),
            open_submenu: None,
            submenu_on_right: false,
            is_visible: false,
            shown_at: None,
            _activation_sub: activation_sub,
            _event_task: event_task,
            _dismiss_watch_task: None,
        }
    }

    /// Refreshes state snapshot and prepares the menu when shown near the tray cursor.
    pub(crate) fn on_shown(
        &mut self,
        submenu_on_right: bool,
        hwnd: Option<PlatformWindowHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        {
            let runtime = cx.global::<AppRuntime>();
            let state = runtime.state();
            self.config = state.config().clone();
            self.sidebar_open = state.is_sidebar_open();
            #[cfg(debug_assertions)]
            {
                self.debug_override = state.debug_notch_override();
            }
        }
        let now = Instant::now();
        self.submenu_on_right = submenu_on_right;
        self.open_submenu = None;
        self.is_visible = true;
        self.shown_at = Some(now);
        self._dismiss_watch_task = hwnd.map(|handle| self.spawn_dismiss_watcher(handle, now, cx));
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Marks the tray popup hidden and resets transient submenu hover state.
    pub(crate) fn on_hidden(&mut self, cx: &mut Context<Self>) {
        self.is_visible = false;
        self.shown_at = None;
        self.open_submenu = None;
        self._dismiss_watch_task = None;
        cx.notify();
    }

    /// Watches for outside clicks and foreground loss only while `tray_menu_win` is visible.
    ///
    /// Windows Shell right-click tray callbacks can prevent `SetForegroundWindow` from acquiring
    /// activation, so `WM_ACTIVATE(WA_INACTIVE)` alone is insufficient.
    fn spawn_dismiss_watcher(
        &self,
        hwnd: PlatformWindowHandle,
        shown_at: Instant,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let event_bus = self.event_bus.clone();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let mut tracker = PopupDismissTracker::new();
            loop {
                let allow_fg_loss = shown_at.elapsed() >= BLUR_HIDE_GRACE;
                if let Ok(snapshot) = win_platform::query_popup_dismiss_snapshot(hwnd)
                    && tracker.should_dismiss(snapshot, allow_fg_loss)
                {
                    if let Err(err) = event_bus.send_command(AppCommand::HideTrayMenu) {
                        tracing::warn!(?err, "[tray-menu] failed to request hide from watcher");
                    }
                    break;
                }
                cx.background_executor().timer(DISMISS_POLL_INTERVAL).await;
                let still_visible = this
                    .read_with(cx, |view, _| view.is_visible)
                    .unwrap_or(false);
                if !still_visible {
                    break;
                }
            }
        })
    }

    fn request_close(&self) {
        if let Err(err) = self.event_bus.send_command(AppCommand::HideTrayMenu) {
            tracing::warn!(?err, "[tray-menu] failed to request hide");
        }
    }

    fn dispatch_and_close(&self, cmd: AppCommand) {
        self.request_close();
        if let Err(err) = self.event_bus.send_command(cmd) {
            tracing::warn!(?err, "[tray-menu] failed to dispatch command");
        }
    }

    fn dispatch_keep_open(&self, cmd: AppCommand) {
        if let Err(err) = self.event_bus.send_command(cmd) {
            tracing::warn!(?err, "[tray-menu] failed to dispatch command");
        }
    }

    fn spawn_event_listener(event_bus: &EventBus, cx: &mut Context<Self>) -> Task<()> {
        let mut rx = event_bus.subscribe();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            loop {
                match rx.recv().await {
                    Ok(StateEvent::ConfigChanged(next)) => {
                        if this
                            .update(cx, |view, cx| {
                                view.config = next;
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(StateEvent::SidebarVisibilityChanged(open)) => {
                        if this
                            .update(cx, |view, cx| {
                                view.sidebar_open = open;
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    #[cfg(debug_assertions)]
                    Ok(StateEvent::DebugNotchOverrideChanged(override_state)) => {
                        if this
                            .update(cx, |view, cx| {
                                view.debug_override = override_state;
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(EventRecvError::Lagged(skipped)) => {
                        tracing::warn!(skipped, "[tray-menu] EventBus lagged; resyncing state");
                        if this
                            .update(cx, |view, cx| {
                                let runtime = cx.global::<AppRuntime>();
                                let state = runtime.state();
                                view.config = state.config().clone();
                                view.sidebar_open = state.is_sidebar_open();
                                #[cfg(debug_assertions)]
                                {
                                    view.debug_override = state.debug_notch_override();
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

    fn render_submenu_card(&self, kind: TraySubmenu, cx: &mut Context<Self>) -> AnyElement {
        let items: Vec<AnyElement> = match kind {
            TraySubmenu::Avoid => AvoidMode::ALL
                .into_iter()
                .enumerate()
                .map(|(idx, mode)| {
                    let active = self.config.avoid_mode() == mode;
                    submenu_item(
                        SharedString::from(format!("tray-avoid-{idx}")),
                        mode.label(),
                        active,
                        cx.listener(move |this, _, _, _| {
                            this.dispatch_and_close(AppCommand::SetAvoidMode(mode));
                        }),
                    )
                })
                .collect(),
            TraySubmenu::Idle => IdleMode::ALL
                .into_iter()
                .enumerate()
                .map(|(idx, mode)| {
                    let active = self.config.idle_mode() == mode;
                    submenu_item(
                        SharedString::from(format!("tray-idle-{idx}")),
                        mode.label(),
                        active,
                        cx.listener(move |this, _, _, _| {
                            this.dispatch_and_close(AppCommand::SetIdleMode(mode));
                        }),
                    )
                })
                .collect(),
            #[cfg(debug_assertions)]
            TraySubmenu::Debug => DEBUG_OVERRIDES
                .into_iter()
                .enumerate()
                .map(|(idx, ov)| {
                    let active = self.debug_override == ov;
                    submenu_item(
                        SharedString::from(format!("tray-debug-{idx}")),
                        debug_override_label(ov),
                        active,
                        cx.listener(move |this, _, _, _| {
                            this.dispatch_and_close(AppCommand::SetDebugNotchOverride(ov));
                        }),
                    )
                })
                .collect(),
        };

        v_flex()
            .w(px(TRAY_MENU_SUBMENU_WIDTH))
            .p(px(5.0))
            .gap(px(2.0))
            .rounded(px(10.0))
            .bg(rgba(SURFACE_BG))
            .border_1()
            .border_color(rgba(SURFACE_BORDER))
            .shadow(popup_card_shadow())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
            .children(items)
            .into_any_element()
    }
}

impl Render for TrayMenuView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let features = self.config.features();
        let launcher_enabled = features.launcher();
        let sidebar_enabled = features.has_any_sidebar_feature();
        let launcher_shortcut = self.config.shortcuts().display_opt(ShortcutId::Launcher);
        let sidebar_shortcut = self.config.shortcuts().display_opt(ShortcutId::Sidebar);
        let sidebar_label = if self.sidebar_open {
            "隐藏侧边栏"
        } else {
            "打开侧边栏"
        };
        let sidebar_icon = if self.sidebar_open {
            IconName::PanelRightClose
        } else {
            IconName::PanelRightOpen
        };

        let scale = self.config.ui_scale();
        let can_dec = scale > UiScale::MIN;
        let can_inc = scale < UiScale::MAX;

        let mut main_card = v_flex()
            .w(px(TRAY_MENU_MAIN_WIDTH))
            .p(px(CARD_PADDING))
            .gap(px(ROW_GAP))
            .rounded(px(12.0))
            .bg(rgba(SURFACE_BG))
            .border_1()
            .border_color(rgba(SURFACE_BORDER))
            .shadow(popup_card_shadow())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
            .child(submenu_trigger_row(
                "tray-row-avoid",
                IconName::Shield,
                "防冲突模式",
                self.config.avoid_mode().label(),
                self.open_submenu == Some(TraySubmenu::Avoid),
                self.submenu_on_right,
                cx.listener(|this, hovered: &bool, _, cx| {
                    if *hovered && this.open_submenu != Some(TraySubmenu::Avoid) {
                        this.open_submenu = Some(TraySubmenu::Avoid);
                        cx.notify();
                    }
                }),
                cx.listener(|this, _, _, cx| {
                    this.open_submenu = if this.open_submenu == Some(TraySubmenu::Avoid) {
                        None
                    } else {
                        Some(TraySubmenu::Avoid)
                    };
                    cx.notify();
                }),
            ))
            .child(submenu_trigger_row(
                "tray-row-idle",
                IconName::Monitor,
                "待机形态",
                self.config.idle_mode().label(),
                self.open_submenu == Some(TraySubmenu::Idle),
                self.submenu_on_right,
                cx.listener(|this, hovered: &bool, _, cx| {
                    if *hovered && this.open_submenu != Some(TraySubmenu::Idle) {
                        this.open_submenu = Some(TraySubmenu::Idle);
                        cx.notify();
                    }
                }),
                cx.listener(|this, _, _, cx| {
                    this.open_submenu = if this.open_submenu == Some(TraySubmenu::Idle) {
                        None
                    } else {
                        Some(TraySubmenu::Idle)
                    };
                    cx.notify();
                }),
            ))
            .child(scale_stepper_row(
                scale,
                can_dec,
                can_inc,
                cx.listener(|this, hovered: &bool, _, cx| {
                    if *hovered && this.open_submenu.is_some() {
                        this.open_submenu = None;
                        cx.notify();
                    }
                }),
                cx.listener(move |this, _, _, _| {
                    if can_dec {
                        this.dispatch_keep_open(AppCommand::SetUiScale(scale.decrement()));
                    }
                }),
                cx.listener(move |this, _, _, _| {
                    if can_inc {
                        this.dispatch_keep_open(AppCommand::SetUiScale(scale.increment()));
                    }
                }),
            ));

        #[cfg(debug_assertions)]
        {
            main_card = main_card.child(submenu_trigger_row(
                "tray-row-debug",
                IconName::Bug,
                "Debug 状态",
                if self.debug_override.is_some() {
                    "Mock"
                } else {
                    "真实"
                },
                self.open_submenu == Some(TraySubmenu::Debug),
                self.submenu_on_right,
                cx.listener(|this, hovered: &bool, _, cx| {
                    if *hovered && this.open_submenu != Some(TraySubmenu::Debug) {
                        this.open_submenu = Some(TraySubmenu::Debug);
                        cx.notify();
                    }
                }),
                cx.listener(|this, _, _, cx| {
                    this.open_submenu = if this.open_submenu == Some(TraySubmenu::Debug) {
                        None
                    } else {
                        Some(TraySubmenu::Debug)
                    };
                    cx.notify();
                }),
            ));
        }

        main_card = main_card
            .child(menu_divider())
            .child(action_row(
                "tray-row-launcher",
                IconName::Search,
                "快捷搜索",
                launcher_shortcut,
                launcher_enabled,
                false,
                cx.listener(|this, hovered: &bool, _, cx| {
                    if *hovered && this.open_submenu.is_some() {
                        this.open_submenu = None;
                        cx.notify();
                    }
                }),
                cx.listener(move |this, _, _, _| {
                    if launcher_enabled {
                        this.dispatch_and_close(AppCommand::ToggleLauncher);
                    }
                }),
            ))
            .child(action_row(
                "tray-row-sidebar",
                sidebar_icon,
                sidebar_label,
                sidebar_shortcut,
                sidebar_enabled,
                false,
                cx.listener(|this, hovered: &bool, _, cx| {
                    if *hovered && this.open_submenu.is_some() {
                        this.open_submenu = None;
                        cx.notify();
                    }
                }),
                cx.listener(move |this, _, _, _| {
                    if sidebar_enabled {
                        this.dispatch_and_close(AppCommand::ToggleSidebar);
                    }
                }),
            ))
            .child(action_row(
                "tray-row-settings",
                IconName::Settings,
                "设置",
                None,
                true,
                false,
                cx.listener(|this, hovered: &bool, _, cx| {
                    if *hovered && this.open_submenu.is_some() {
                        this.open_submenu = None;
                        cx.notify();
                    }
                }),
                cx.listener(|this, _, _, _| {
                    this.dispatch_and_close(AppCommand::OpenSettings);
                }),
            ))
            .child(menu_divider())
            .child(action_row(
                "tray-row-quit",
                IconName::LogOut,
                "退出",
                None,
                true,
                true,
                cx.listener(|this, hovered: &bool, _, cx| {
                    if *hovered && this.open_submenu.is_some() {
                        this.open_submenu = None;
                        cx.notify();
                    }
                }),
                cx.listener(|this, _, _, _| {
                    this.dispatch_and_close(AppCommand::Quit);
                }),
            ));

        let submenu_slot = div()
            .w(px(TRAY_MENU_SUBMENU_WIDTH))
            .h_full()
            .flex_shrink_0()
            .relative()
            .when_some(self.open_submenu, |el, kind| {
                el.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(kind.anchor_top_px()))
                        .child(self.render_submenu_card(kind, cx)),
                )
            });

        let main_slot = div()
            .w(px(TRAY_MENU_MAIN_WIDTH))
            .flex_shrink_0()
            .child(main_card);

        let mut row = h_flex()
            .size_full()
            .items_start()
            .gap(px(TRAY_MENU_SUBMENU_GAP));
        if self.submenu_on_right {
            row = row.child(main_slot).child(submenu_slot);
        } else {
            row = row.child(submenu_slot).child(main_slot);
        }

        div()
            .size_full()
            .bg(transparent_black())
            .px(px(TRAY_MENU_SHADOW_PAD_X))
            .pt(px(TRAY_MENU_SHADOW_PAD_TOP))
            .pb(px(TRAY_MENU_SHADOW_PAD_BOTTOM))
            .key_context(TRAY_MENU_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.request_close()),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, _| this.request_close()),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, _, _, _| this.request_close()),
            )
            .on_action(cx.listener(|this, _: &CloseTrayMenu, _, _| this.request_close()))
            .child(row)
    }
}

fn popup_card_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(0x0F17_2A24).into(),
            offset: point(px(0.0), px(4.0)),
            blur_radius: px(6.0),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(0x0F17_2A12).into(),
            offset: point(px(0.0), px(1.5)),
            blur_radius: px(2.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ]
}

fn menu_divider() -> impl IntoElement {
    div()
        .w_full()
        .h(px(1.0))
        .my(px(4.0))
        .bg(rgba(DIVIDER_COLOR))
}

#[allow(clippy::too_many_arguments)]
fn submenu_trigger_row(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    current_value: &'static str,
    active: bool,
    submenu_on_right: bool,
    on_hover: impl Fn(&bool, &mut Window, &mut App) + 'static,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let chevron = if submenu_on_right {
        IconName::ChevronRight
    } else {
        IconName::ChevronLeft
    };
    let row_bg: Hsla = if active {
        rgba(ROW_ACTIVE_BG).into()
    } else {
        transparent_black()
    };

    h_flex()
        .id(id)
        .w_full()
        .h(px(ROW_HEIGHT))
        .px(px(10.0))
        .rounded(px(7.0))
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .bg(row_bg)
        .cursor_pointer()
        .hover(|s| s.bg(rgba(ROW_HOVER_BG)))
        .on_hover(on_hover)
        .on_click(on_click)
        .child(
            h_flex()
                .items_center()
                .gap(px(8.0))
                .child(Icon::new(icon).size(px(14.0)).text_color(if active {
                    rgba(ACCENT_COLOR)
                } else {
                    rgba(ICON_MUTED)
                }))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(TEXT_PRIMARY))
                        .child(label),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgba(TEXT_SECONDARY))
                        .child(current_value),
                )
                .child(
                    Icon::new(chevron)
                        .size(px(13.0))
                        .text_color(rgba(TEXT_SECONDARY)),
                ),
        )
}

fn scale_stepper_row(
    scale: UiScale,
    can_dec: bool,
    can_inc: bool,
    on_hover: impl Fn(&bool, &mut Window, &mut App) + 'static,
    on_dec: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    on_inc: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    h_flex()
        .id("tray-row-scale")
        .w_full()
        .h(px(ROW_HEIGHT))
        .px(px(10.0))
        .rounded(px(7.0))
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .on_hover(on_hover)
        .child(
            h_flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    Icon::new(IconName::Scaling)
                        .size(px(14.0))
                        .text_color(rgba(ICON_MUTED)),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(TEXT_PRIMARY))
                        .child("界面缩放"),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .h(px(24.0))
                .rounded(px(6.0))
                .bg(rgba(STEPPER_BG))
                .border_1()
                .border_color(rgba(STEPPER_BORDER))
                .overflow_hidden()
                .child(
                    div()
                        .id("tray-scale-dec")
                        .w(px(22.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(if can_dec {
                            rgba(TEXT_PRIMARY)
                        } else {
                            rgba(TEXT_DISABLED)
                        })
                        .when(can_dec, |el| {
                            el.cursor_pointer()
                                .hover(|s| s.bg(rgba(STEPPER_HOVER_BG)))
                                .on_click(on_dec)
                        })
                        .child(Icon::new(IconName::Minus).size(px(11.0))),
                )
                .child(
                    div()
                        .min_w(px(38.0))
                        .px(px(4.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(TEXT_PRIMARY))
                        .child(scale.label()),
                )
                .child(
                    div()
                        .id("tray-scale-inc")
                        .w(px(22.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(if can_inc {
                            rgba(TEXT_PRIMARY)
                        } else {
                            rgba(TEXT_DISABLED)
                        })
                        .when(can_inc, |el| {
                            el.cursor_pointer()
                                .hover(|s| s.bg(rgba(STEPPER_HOVER_BG)))
                                .on_click(on_inc)
                        })
                        .child(Icon::new(IconName::Plus).size(px(11.0))),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn action_row(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    shortcut: Option<String>,
    enabled: bool,
    danger: bool,
    on_hover: impl Fn(&bool, &mut Window, &mut App) + 'static,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let fg = if !enabled {
        rgba(TEXT_DISABLED)
    } else if danger {
        rgba(DANGER_TEXT)
    } else {
        rgba(TEXT_PRIMARY)
    };
    let icon_fg = if !enabled {
        rgba(TEXT_DISABLED)
    } else if danger {
        rgba(DANGER_TEXT)
    } else {
        rgba(ICON_MUTED)
    };

    h_flex()
        .id(id)
        .w_full()
        .h(px(ROW_HEIGHT))
        .px(px(10.0))
        .rounded(px(7.0))
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .on_hover(on_hover)
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(move |s| {
                    if danger {
                        s.bg(rgba(DANGER_HOVER_BG))
                    } else {
                        s.bg(rgba(ROW_HOVER_BG))
                    }
                })
                .on_click(on_click)
        })
        .child(
            h_flex()
                .items_center()
                .gap(px(8.0))
                .child(Icon::new(icon).size(px(14.0)).text_color(icon_fg))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .child(label),
                ),
        )
        .when_some(shortcut, |el, hint| {
            el.child(
                div()
                    .text_size(px(11.0))
                    .text_color(if enabled {
                        rgba(TEXT_SECONDARY)
                    } else {
                        rgba(TEXT_DISABLED)
                    })
                    .child(hint),
            )
        })
}

fn submenu_item(
    id: SharedString,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    h_flex()
        .id(id)
        .w_full()
        .h(px(30.0))
        .px(px(9.0))
        .rounded(px(6.0))
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .bg(if active {
            rgba(ROW_ACTIVE_BG).into()
        } else {
            transparent_black()
        })
        .cursor_pointer()
        .hover(|s| s.bg(rgba(ROW_HOVER_BG)))
        .on_click(on_click)
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active {
                    rgba(ACCENT_COLOR)
                } else {
                    rgba(TEXT_PRIMARY)
                })
                .child(label),
        )
        .child(if active {
            Icon::new(IconName::Check)
                .size(px(13.0))
                .text_color(rgba(ACCENT_COLOR))
                .into_any_element()
        } else {
            div().w(px(13.0)).into_any_element()
        })
        .into_any_element()
}
