mod actions;
mod icon_cache;
mod icons;
mod input_bar;
mod result_list;
mod search;
mod tabs;

use std::time::{Duration, Instant};

use blackhole::BlackholeService;
use clipboard::ClipboardService;
use core_state::{AppCommand, EventBus, EventRecvError, FeatureToggles, StateEvent};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::{
    App, AppContext as _, AsyncApp, BorrowAppContext as _, Context, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, KeyBinding, MouseButton, ParentElement as _, Render,
    ScrollHandle, Styled as _, Subscription, Task, Window, actions, point, px, rgba,
    transparent_black,
};
use launcher::{CalcResult, GroupCount, LauncherService, SearchResult, SearchTab};
use win_platform::EverythingClient;

use crate::state::AppRuntime;
use crate::theme::{
    LAUNCHER_CARD_GAP, LAUNCHER_SHADOW_PAD_BOTTOM, LAUNCHER_SHADOW_PAD_TOP, LAUNCHER_SHADOW_PAD_X,
};
use crate::ui::common::TextWidthCache;
use icon_cache::AppIconCache;
use input_bar::{launcher_card_shadow, render_input_bar};
use result_list::{render_footer_bar, render_result_list};
use tabs::render_tab_bar;

const LAUNCHER_KEY_CONTEXT: &str = "Launcher";
const BLUR_HIDE_GRACE: Duration = Duration::from_millis(150);

actions!(
    launcher,
    [
        CloseLauncher,
        SelectPrev,
        SelectNext,
        ConfirmPrimary,
        RevealSelected,
        StashToBlackhole,
        PrevTab,
        NextTab,
    ]
);

/// Registers launcher keyboard shortcuts scoped to `launcher_win`.
pub(crate) fn init_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", CloseLauncher, Some(LAUNCHER_KEY_CONTEXT)),
        KeyBinding::new("up", SelectPrev, Some(LAUNCHER_KEY_CONTEXT)),
        KeyBinding::new("down", SelectNext, Some(LAUNCHER_KEY_CONTEXT)),
        KeyBinding::new("enter", ConfirmPrimary, Some(LAUNCHER_KEY_CONTEXT)),
        KeyBinding::new("ctrl-enter", RevealSelected, Some(LAUNCHER_KEY_CONTEXT)),
        KeyBinding::new("ctrl-b", StashToBlackhole, Some(LAUNCHER_KEY_CONTEXT)),
        KeyBinding::new("alt-left", PrevTab, Some(LAUNCHER_KEY_CONTEXT)),
        KeyBinding::new("alt-right", NextTab, Some(LAUNCHER_KEY_CONTEXT)),
    ]);
}

/// Central Spotlight-style quick launcher window view (`launcher_win`).
pub(crate) struct LauncherView {
    pub(super) event_bus: EventBus,
    pub(super) launcher_service: LauncherService,
    pub(super) everything_client: Option<EverythingClient>,
    pub(super) clipboard_service: Option<ClipboardService>,
    pub(super) blackhole_service: Option<BlackholeService>,
    pub(super) query_input: Entity<InputState>,
    focus_handle: FocusHandle,
    pub(super) scroll_handle: ScrollHandle,
    pub(super) ui_scale: f32,
    pub(super) features: FeatureToggles,
    pub(super) active_tab: SearchTab,
    pub(super) query: String,
    pub(super) calc_result: Option<CalcResult>,
    pub(super) app_hits: Vec<SearchResult>,
    pub(super) file_hits: Vec<SearchResult>,
    pub(super) clipboard_hits: Vec<SearchResult>,
    pub(super) system_hits: Vec<SearchResult>,
    pub(super) results: Vec<SearchResult>,
    pub(super) group_counts: Vec<GroupCount>,
    pub(super) file_total_count: usize,
    pub(super) file_loading_more: bool,
    pub(super) selected_index: usize,
    pub(super) user_selected_list: bool,
    pub(super) everything_available: bool,
    pub(super) request_id: u64,
    pub(super) is_expanded: bool,
    icon_cache: AppIconCache,
    ghost_cache: TextWidthCache,
    is_visible: bool,
    shown_at: Option<Instant>,
    pub(super) toast_message: Option<String>,
    _subscriptions: Vec<Subscription>,
    _event_task: Task<()>,
    pub(super) _clipboard_task: Option<Task<()>>,
    pub(super) _file_task: Option<Task<()>>,
    pub(super) _file_more_task: Option<Task<()>>,
    pub(super) _toast_task: Option<Task<()>>,
}

impl LauncherView {
    /// Initializes `LauncherView` from `AppRuntime` and binds input/activation/event listeners.
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (
            event_bus,
            launcher_service,
            everything_client,
            clipboard_service,
            blackhole_service,
            ui_scale,
            features,
        ) = cx.update_global::<AppRuntime, _>(|runtime, _| {
            (
                runtime.event_bus(),
                runtime.get_or_init_launcher_service(),
                runtime.everything_client(),
                runtime.clipboard_service(),
                runtime.blackhole_service(),
                runtime.state().config().ui_scale_factor(),
                *runtime.state().config().features(),
            )
        });

        let query_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("搜索应用、文件、剪贴板、系统指令或表达式…")
        });

        let input_sub = cx.subscribe_in(&query_input, window, |view, state, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                let next = state.read(cx).value().to_string();
                if view.query != next {
                    view.on_query_changed(next, cx);
                }
            }
        });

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
            event_bus,
            launcher_service,
            everything_client,
            clipboard_service,
            blackhole_service,
            query_input,
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            ui_scale,
            features,
            active_tab: SearchTab::All,
            query: String::new(),
            calc_result: None,
            app_hits: Vec::new(),
            file_hits: Vec::new(),
            clipboard_hits: Vec::new(),
            system_hits: Vec::new(),
            results: Vec::new(),
            group_counts: Vec::new(),
            file_total_count: 0,
            file_loading_more: false,
            selected_index: 0,
            user_selected_list: false,
            everything_available: true,
            request_id: 0,
            is_expanded: false,
            icon_cache: AppIconCache::new(),
            ghost_cache: TextWidthCache::default(),
            is_visible: false,
            shown_at: None,
            toast_message: None,
            _subscriptions: vec![input_sub, activation_sub],
            _event_task: event_task,
            _clipboard_task: None,
            _file_task: None,
            _file_more_task: None,
            _toast_task: None,
        }
    }

    fn reset_transient_results(&mut self, shrink: bool) {
        self.active_tab = SearchTab::All;
        self.calc_result = None;
        self.app_hits.clear();
        self.file_hits.clear();
        self.clipboard_hits.clear();
        self.system_hits.clear();
        self.results.clear();
        self.group_counts.clear();
        if shrink {
            self.app_hits.shrink_to_fit();
            self.file_hits.shrink_to_fit();
            self.clipboard_hits.shrink_to_fit();
            self.system_hits.shrink_to_fit();
            self.results.shrink_to_fit();
            self.group_counts.shrink_to_fit();
        }
        self.file_total_count = 0;
        self.file_loading_more = false;
        self._file_more_task = None;
        self.selected_index = 0;
        self.user_selected_list = false;
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
    }

    /// Prepares the launcher when revealed in compact empty-input mode without running default queries.
    pub(crate) fn on_shown(&mut self, ui_scale: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.ui_scale = ui_scale;
        self.is_visible = true;
        self.is_expanded = false;
        self.shown_at = Some(Instant::now());
        self.reset_transient_results(false);
        self.focus_input(window, cx);
        cx.notify();
    }

    /// Resets transient input, selection, in-flight searches, and cached icon VRAM when hidden.
    pub(crate) fn on_hidden(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_visible = false;
        self.is_expanded = false;
        self.shown_at = None;
        self.request_id = self.request_id.wrapping_add(1);
        self._file_task = None;
        self._clipboard_task = None;
        self._toast_task = None;
        self.toast_message = None;
        self.query.clear();
        self.reset_transient_results(true);
        self.icon_cache.clear(Some(window), cx);
        self.query_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        cx.notify();
    }

    pub(super) fn request_close(&self) {
        if let Err(err) = self
            .event_bus
            .send_command(AppCommand::SetLauncherOpen(false))
        {
            tracing::warn!(?err, "[launcher] failed to dispatch close command");
        }
    }

    fn spawn_event_listener(event_bus: &EventBus, cx: &mut Context<Self>) -> Task<()> {
        let mut rx = event_bus.subscribe();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            loop {
                match rx.recv().await {
                    Ok(StateEvent::ConfigChanged(cfg)) => {
                        if this
                            .update(cx, |view, cx| {
                                view.ui_scale = cfg.ui_scale_factor();
                                view.features = *cfg.features();
                                if !view.features.clipboard() {
                                    view.clipboard_hits.clear();
                                    view.rebuild_aggregated_results();
                                }
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(StateEvent::ServicesChanged) => {
                        if this
                            .update(cx, |view, cx| {
                                view.sync_services_from_runtime(cx);
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(EventRecvError::Lagged(skipped)) => {
                        tracing::warn!(skipped, "[launcher] EventBus lagged; resyncing state");
                        if this
                            .update(cx, |view, cx| {
                                let (ui_scale, features) = {
                                    let cfg = cx.global::<AppRuntime>().state().config();
                                    (cfg.ui_scale_factor(), *cfg.features())
                                };
                                view.ui_scale = ui_scale;
                                view.features = features;
                                if !view.features.clipboard() {
                                    view.clipboard_hits.clear();
                                    view.rebuild_aggregated_results();
                                }
                                view.sync_services_from_runtime(cx);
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

    fn sync_services_from_runtime(&mut self, cx: &mut Context<Self>) {
        let (ev, cb, bh) = {
            let runtime = cx.global::<AppRuntime>();
            (
                runtime.everything_client(),
                runtime.clipboard_service(),
                runtime.blackhole_service(),
            )
        };
        let ev_added = self.everything_client.is_none() && ev.is_some();
        let cb_added = self.clipboard_service.is_none() && cb.is_some();
        self.everything_client = ev;
        if ev_added {
            self.everything_available = true;
        } else if self.everything_client.is_none() {
            self.everything_available = false;
        }
        self.clipboard_service = cb;
        if self.clipboard_service.is_none() && !self.clipboard_hits.is_empty() {
            self.clipboard_hits.clear();
            self.rebuild_aggregated_results();
        }
        self.blackhole_service = bh;
        if self.is_visible && !self.query.trim().is_empty() && (ev_added || cb_added) {
            self.request_id = self.request_id.wrapping_add(1);
            self.run_search(cx);
        }
    }
}

impl Render for LauncherView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.ui_scale;
        let expanded = self.is_expanded;
        let is_dark = cx.theme().is_dark();
        let input_bar = render_input_bar(
            &self.query_input,
            &self.query,
            self.calc_result.as_ref(),
            self.user_selected_list,
            &mut self.ghost_cache,
            s,
            window,
            cx,
        );

        let mut root = v_flex()
            .size_full()
            .bg(transparent_black())
            .pt(px(LAUNCHER_SHADOW_PAD_TOP * s))
            .pb(px(LAUNCHER_SHADOW_PAD_BOTTOM * s))
            .px(px(LAUNCHER_SHADOW_PAD_X * s))
            .gap(px(LAUNCHER_CARD_GAP * s))
            .key_context(LAUNCHER_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.request_close()),
            )
            .on_action(cx.listener(|this, _: &CloseLauncher, _, _| this.request_close()))
            .on_action(cx.listener(|this, _: &SelectPrev, _, cx| this.move_selection(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.move_selection(1, cx)))
            .on_action(cx.listener(|this, _: &ConfirmPrimary, _, cx| this.confirm_primary(cx)))
            .on_action(cx.listener(|this, _: &RevealSelected, _, _| this.reveal_selected()))
            .on_action(cx.listener(|this, _: &StashToBlackhole, _, cx| this.stash_to_blackhole(cx)))
            .on_action(cx.listener(|this, _: &PrevTab, _, cx| {
                this.select_tab(this.active_tab.prev(), cx);
            }))
            .on_action(cx.listener(|this, _: &NextTab, _, cx| {
                this.select_tab(this.active_tab.next(), cx);
            }))
            .text_color(if is_dark {
                cx.theme().foreground
            } else {
                rgba(0x0F17_2AFF).into()
            })
            .child(input_bar);

        if expanded {
            let tab_bar = render_tab_bar(
                self.active_tab,
                Box::new(cx.listener(|this, tab: &SearchTab, window, cx| {
                    this.select_tab(*tab, cx);
                    this.focus_input(window, cx);
                })),
                cx,
            );
            let list = render_result_list(
                self.active_tab,
                &self.results,
                &self.group_counts,
                self.selected_index,
                self.user_selected_list,
                self.calc_result.is_some(),
                self.everything_available,
                self.file_total_count,
                self.file_loading_more,
                &mut self.icon_cache,
                &self.scroll_handle,
                Box::new(cx.listener(|this, idx: &usize, _, cx| {
                    this.selected_index = *idx;
                    this.user_selected_list = true;
                    this.activate_index(*idx, cx);
                })),
                Box::new(cx.listener(|this, _, _, cx| {
                    this.on_list_scroll(cx);
                })),
                cx,
            );
            let footer = render_footer_bar(self.toast_message.as_deref(), cx);

            let results_card = v_flex()
                .w_full()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .rounded(px(20.0 * s))
                .bg(if is_dark {
                    cx.theme().popover.opacity(0.96)
                } else {
                    rgba(0xFFFF_FFF5).into()
                })
                .border_1()
                .border_color(if is_dark {
                    cx.theme().border
                } else {
                    rgba(0x0F17_2A1A).into()
                })
                .shadow(launcher_card_shadow(s))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(tab_bar)
                .child(list)
                .child(footer);

            root = root.child(results_card);
        }

        root
    }
}
