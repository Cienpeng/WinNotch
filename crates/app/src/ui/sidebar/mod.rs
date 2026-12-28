mod rail;
mod tabs;

pub(crate) use tabs::{ToolbarButtonTone, render_toolbar_icon_button};

use std::path::PathBuf;

use core_state::{AppCommand, AppConfig, EventBus, EventRecvError, SidebarTab, StateEvent};
use gpui_kit::component::{ActiveTheme as _, IconName, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, AsyncApp, Context, Entity, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Render, Styled as _,
    Task, Window, actions, div,
};

use crate::state::AppRuntime;
use tabs::{
    BlackholeTabView, ClipboardTabView, FileLockTabView, StickerBoardTabView, StickyNoteTabView,
};

const SIDEBAR_KEY_CONTEXT: &str = "Sidebar";

actions!(sidebar, [CloseSidebar]);

/// Registers keyboard shortcuts scoped to the `sidebar_win` drawer (`Esc` to close).
pub(crate) fn init_keybindings(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "escape",
        CloseSidebar,
        Some(SIDEBAR_KEY_CONTEXT),
    )]);
    tabs::init_blackhole_keys(cx);
    tabs::init_sticker_board_keys(cx);
}

/// Right-docked Acrylic drawer with a left vertical icon rail + settings gear.
///
/// Tab views are lazily created on first visit and dropped when their backing feature is disabled.
pub(crate) struct SidebarView {
    config: AppConfig,
    event_bus: EventBus,
    focus_handle: FocusHandle,
    active_tab: SidebarTab,
    blackhole_tab: Option<Entity<BlackholeTabView>>,
    clipboard_tab: Option<Entity<ClipboardTabView>>,
    sticky_note_tab: Option<Entity<StickyNoteTabView>>,
    file_lock_tab: Option<Entity<FileLockTabView>>,
    sticker_board_tab: Option<Entity<StickerBoardTabView>>,
    _event_task: Task<()>,
}

impl SidebarView {
    /// Initializes `SidebarView` from `AppRuntime`, lazily creating only the active tab entity.
    pub(crate) fn new(
        initial_tab: Option<SidebarTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (config, event_bus) = {
            let runtime = cx.global::<AppRuntime>();
            (runtime.state().config().clone(), runtime.event_bus())
        };
        let active_tab = initial_tab
            .unwrap_or_default()
            .resolve_available(config.features())
            .unwrap_or_default();
        let event_task = Self::spawn_event_listener(&event_bus, cx);
        let mut view = Self {
            config,
            event_bus,
            focus_handle: cx.focus_handle(),
            active_tab,
            blackhole_tab: None,
            clipboard_tab: None,
            sticky_note_tab: None,
            file_lock_tab: None,
            sticker_board_tab: None,
            _event_task: event_task,
        };
        view.ensure_tab(active_tab, window, cx);
        view
    }

    /// Returns the currently displayed sidebar tab.
    pub(crate) const fn active_tab(&self) -> SidebarTab {
        self.active_tab
    }

    /// Ensures the active tab's entity exists when its feature is enabled.
    pub(crate) fn ensure_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_tab(self.active_tab, window, cx);
    }

    fn ensure_tab(&mut self, tab: SidebarTab, window: &mut Window, cx: &mut Context<Self>) {
        if !tab.is_enabled(self.config.features()) {
            return;
        }
        match tab {
            SidebarTab::Blackhole => {
                if self.blackhole_tab.is_none() {
                    self.blackhole_tab = Some(cx.new(|cx| BlackholeTabView::new(window, cx)));
                }
            }
            SidebarTab::Clipboard => {
                if self.clipboard_tab.is_none() {
                    self.clipboard_tab = Some(cx.new(|cx| ClipboardTabView::new(window, cx)));
                }
            }
            SidebarTab::StickyNote => {
                if self.sticky_note_tab.is_none() {
                    self.sticky_note_tab = Some(cx.new(|cx| StickyNoteTabView::new(window, cx)));
                }
            }
            SidebarTab::FileLock => {
                if self.file_lock_tab.is_none() {
                    self.file_lock_tab = Some(cx.new(FileLockTabView::new));
                }
            }
            SidebarTab::StickerBoard => {
                if self.sticker_board_tab.is_none() {
                    self.sticker_board_tab = Some(cx.new(StickerBoardTabView::new));
                }
            }
        }
    }

    fn drop_disabled_tabs(&mut self) {
        let features = self.config.features();
        if !features.blackhole() {
            self.blackhole_tab = None;
        }
        if !features.clipboard() {
            self.clipboard_tab = None;
        }
        if !features.sticky_note() {
            self.sticky_note_tab = None;
        }
        if !features.file_lock() {
            self.file_lock_tab = None;
        }
        if !features.sticker_board() {
            self.sticker_board_tab = None;
        }
    }

    /// Drops cached GPU textures and transient item lists across all initialized tabs before hiding.
    pub(crate) fn on_hidden(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = &self.blackhole_tab {
            tab.update(cx, |v, cx| v.on_sidebar_hidden(cx));
        }
        if let Some(tab) = &self.clipboard_tab {
            tab.update(cx, |v, cx| v.on_sidebar_hidden(window, cx));
        }
        if let Some(tab) = &self.sticky_note_tab {
            tab.update(cx, |v, cx| v.on_sidebar_hidden(cx));
        }
        if let Some(tab) = &self.sticker_board_tab {
            tab.update(cx, |v, cx| v.on_sidebar_hidden(window, cx));
        }
    }

    /// Returns a cloned focus handle for the active tab's preferred input target.
    pub(crate) fn active_focus_handle(&self, cx: &App) -> FocusHandle {
        if self.active_tab == SidebarTab::StickerBoard
            && let Some(tab) = &self.sticker_board_tab
        {
            tab.read(cx).focus_handle()
        } else {
            self.focus_handle.clone()
        }
    }

    /// Switches to `tab` when its backing feature is enabled, lazily initializing it and updating focus.
    pub(crate) fn select_tab(
        &mut self,
        tab: SidebarTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !tab.is_enabled(self.config.features()) {
            return;
        }
        self.active_tab = tab;
        self.ensure_tab(tab, window, cx);
        let handle = self.active_focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Switches to the File Lock Detective tab, injects `paths`, and starts an async lock scan.
    pub(crate) fn open_file_lock_targets(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if !self.config.features().file_lock() || paths.is_empty() {
            return;
        }
        self.active_tab = SidebarTab::FileLock;
        let tab = self
            .file_lock_tab
            .get_or_insert_with(|| cx.new(FileLockTabView::new));
        tab.update(cx, |tab, cx| {
            tab.set_targets(paths, cx);
        });
        cx.notify();
    }

    fn spawn_event_listener(event_bus: &EventBus, cx: &mut Context<Self>) -> Task<()> {
        let mut rx = event_bus.subscribe();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            loop {
                match rx.recv().await {
                    Ok(StateEvent::ConfigChanged(next_config)) => {
                        let updated = this.update(cx, |view, cx| {
                            if let Some(next_tab) =
                                view.active_tab.resolve_available(next_config.features())
                            {
                                view.active_tab = next_tab;
                            }
                            view.config = next_config;
                            view.drop_disabled_tabs();
                            cx.notify();
                        });
                        if updated.is_err() {
                            break;
                        }
                    }
                    Err(EventRecvError::Lagged(skipped)) => {
                        tracing::warn!(skipped, "[sidebar] EventBus lagged; resyncing config");
                        let updated = this.update(cx, |view, cx| {
                            let next_config =
                                cx.global::<AppRuntime>().state().config().clone();
                            if let Some(next_tab) =
                                view.active_tab.resolve_available(next_config.features())
                            {
                                view.active_tab = next_tab;
                            }
                            view.config = next_config;
                            view.drop_disabled_tabs();
                            cx.notify();
                        });
                        if updated.is_err() {
                            break;
                        }
                    }
                    Ok(StateEvent::QuitRequested) | Err(EventRecvError::Closed) => break,
                    Ok(StateEvent::SidebarVisibilityChanged(_))
                    | Ok(StateEvent::AvoidStageChanged(_))
                    | Ok(StateEvent::NotchStateChanged(_))
                    | Ok(StateEvent::BlackholeDragActiveChanged(_))
                    | Ok(StateEvent::BlackholeCountChanged(_))
                    | Ok(StateEvent::BlackholeFilesIngested { .. })
                    | Ok(StateEvent::ClipboardHistoryChanged)
                    | Ok(StateEvent::LyricsCacheChanged)
                    | Ok(StateEvent::StickyNotesChanged)
                    | Ok(StateEvent::StickerBoardChanged)
                    | Ok(StateEvent::StickerWindowsChanged)
                    | Ok(StateEvent::ServicesChanged)
                    | Ok(StateEvent::LauncherVisibilityChanged(_))
                    | Ok(StateEvent::PinFeedback { .. })
                    | Ok(StateEvent::SettingsToast { .. }) => {}
                    #[cfg(debug_assertions)]
                    Ok(StateEvent::DebugNotchOverrideChanged(_)) => {}
                }
            }
        })
    }

    fn request_close(&self) {
        if let Err(err) = self
            .event_bus
            .send_command(AppCommand::SetSidebarOpen(false))
        {
            tracing::warn!(?err, "failed to request sidebar close");
        }
    }
}

impl Render for SidebarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_tab(self.active_tab, window, cx);
        let this_entity = cx.entity();
        let settings_bus = self.event_bus.clone();
        let rail = rail::render_rail(
            self.config.features(),
            self.config.shortcuts(),
            self.active_tab,
            self.config.ui_scale_factor(),
            move |tab, window, app_cx| {
                this_entity.update(app_cx, |view, cx| {
                    view.select_tab(tab, window, cx);
                });
            },
            move |_| {
                if let Err(err) = settings_bus.send_command(AppCommand::OpenSettings) {
                    tracing::warn!(?err, "failed to request opening settings_win");
                }
            },
            cx,
        );

        let content_pane = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .p_3()
            .gap_3()
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.active_tab.label()),
                    )
                    .child(tabs::render_card_icon_button(
                        "sidebar-close",
                        IconName::Close,
                        false,
                        tabs::ToolbarButtonTone::Danger,
                        "收起",
                        Box::new(cx.listener(|this, _, _, _| {
                            this.request_close();
                        })),
                        cx,
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(tabs::render_tab(
                        self.active_tab,
                        self.blackhole_tab.as_ref(),
                        self.clipboard_tab.as_ref(),
                        self.sticky_note_tab.as_ref(),
                        self.file_lock_tab.as_ref(),
                        self.sticker_board_tab.as_ref(),
                    )),
            );

        h_flex()
            .size_full()
            .overflow_hidden()
            .key_context(SIDEBAR_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &CloseSidebar, _, _| {
                this.request_close();
            }))
            .bg(cx.theme().background.opacity(0.76))
            .text_color(cx.theme().foreground)
            .border_l_1()
            .border_color(cx.theme().border)
            .child(rail)
            .child(content_pane)
    }
}
