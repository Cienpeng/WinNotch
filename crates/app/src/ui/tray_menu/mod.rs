mod items;
mod submenus;

use std::time::{Duration, Instant};

#[cfg(debug_assertions)]
use core_state::NotchState;
use core_state::{
    AppCommand, AppConfig, EventBus, EventRecvError, ShortcutId, StateEvent, UiScale,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AsyncApp, ClickEvent, Context, FocusHandle, InteractiveElement as _, IntoElement,
    KeyBinding, MouseButton, ParentElement as _, Render, Styled as _, Subscription, Task, Window,
    actions, div, px, rgba, transparent_black,
};
use win_platform::{PlatformWindowHandle, PopupDismissTracker, TrayMenuLayout};

use crate::state::AppRuntime;
use items::{
    CARD_PADDING, ROW_GAP, SURFACE_BG, SURFACE_BORDER, action_row, menu_divider, popup_card_shadow,
    scale_stepper_row, submenu_trigger_row,
};
use submenus::TraySubmenu;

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

/// Custom rounded white system-tray context popup view (`tray_menu_win`).
pub(crate) struct TrayMenuView {
    pub(super) config: AppConfig,
    sidebar_open: bool,
    #[cfg(debug_assertions)]
    pub(super) debug_override: Option<NotchState>,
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

    pub(super) fn dispatch_and_close(&self, cmd: AppCommand) {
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

    fn hover_open_submenu(
        kind: TraySubmenu,
        cx: &mut Context<Self>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        cx.listener(move |this, hovered: &bool, _, cx| {
            if *hovered && this.open_submenu != Some(kind) {
                this.open_submenu = Some(kind);
                cx.notify();
            }
        })
    }

    fn click_toggle_submenu(
        kind: TraySubmenu,
        cx: &mut Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _, _, cx| {
            this.open_submenu = if this.open_submenu == Some(kind) {
                None
            } else {
                Some(kind)
            };
            cx.notify();
        })
    }

    fn hover_close_submenu(
        cx: &mut Context<Self>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        cx.listener(|this, hovered: &bool, _, cx| {
            if *hovered && this.open_submenu.is_some() {
                this.open_submenu = None;
                cx.notify();
            }
        })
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
                Self::hover_open_submenu(TraySubmenu::Avoid, cx),
                Self::click_toggle_submenu(TraySubmenu::Avoid, cx),
            ))
            .child(submenu_trigger_row(
                "tray-row-idle",
                IconName::Monitor,
                "待机形态",
                self.config.idle_mode().label(),
                self.open_submenu == Some(TraySubmenu::Idle),
                self.submenu_on_right,
                Self::hover_open_submenu(TraySubmenu::Idle, cx),
                Self::click_toggle_submenu(TraySubmenu::Idle, cx),
            ))
            .child(scale_stepper_row(
                scale,
                can_dec,
                can_inc,
                Self::hover_close_submenu(cx),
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
                Self::hover_open_submenu(TraySubmenu::Debug, cx),
                Self::click_toggle_submenu(TraySubmenu::Debug, cx),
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
                Self::hover_close_submenu(cx),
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
                Self::hover_close_submenu(cx),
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
                Self::hover_close_submenu(cx),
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
                Self::hover_close_submenu(cx),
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
