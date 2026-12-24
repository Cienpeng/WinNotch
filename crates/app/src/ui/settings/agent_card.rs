use agent_status::{AgentHookInfo, AgentKind, HookStatus};
use core_state::{AppCommand, AppConfig, EventBus, FeatureId};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::{
    App, FontWeight, IntoElement, ParentElement as _, SharedString, Styled as _, div, px,
};

use super::components::{BadgeTone, section_card, status_badge, toggle_switch};
use super::dispatch_command;

type AgentActionFn = Box<dyn Fn(AgentKind, &mut App) + 'static>;

/// Async action callbacks bound to `SettingsWindow` for lossless Hook management.
pub(super) struct AgentHookCallbacks {
    pub(super) on_refresh: Box<dyn Fn(&mut App) + 'static>,
    pub(super) on_install_all: Box<dyn Fn(&mut App) + 'static>,
    pub(super) on_remove_all: Box<dyn Fn(&mut App) + 'static>,
    pub(super) on_install_one: AgentActionFn,
    pub(super) on_remove_one: AgentActionFn,
}

/// Renders the `Agent 状态监控` settings card with master switch, batch actions, and per-agent rows.
pub(super) fn render_agent_card(
    config: &AppConfig,
    hooks: &[AgentHookInfo],
    busy: bool,
    event_bus: &EventBus,
    callbacks: AgentHookCallbacks,
    cx: &App,
) -> impl IntoElement {
    let enabled = config.features().agent_status();
    let port = config.agent().port();
    let main_bus = event_bus.clone();

    let mut card = section_card(cx).child(
        h_flex()
            .w_full()
            .min_h(px(32.0))
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .w(px(30.0))
                            .h(px(30.0))
                            .flex_shrink_0()
                            .rounded(cx.theme().radius)
                            .bg(cx.theme().secondary)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(IconName::SquareTerminal).size_4().text_color(
                                if enabled {
                                    cx.theme().primary
                                } else {
                                    cx.theme().muted_foreground
                                },
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .child(FeatureId::AgentStatus.label()),
                    ),
            )
            .child(toggle_switch(
                "feat-agent-status",
                enabled,
                false,
                move |next| {
                    dispatch_command(
                        &main_bus,
                        AppCommand::SetFeatureEnabled {
                            feature: FeatureId::AgentStatus,
                            enabled: next,
                        },
                    );
                },
            )),
    );

    if enabled {
        let on_refresh = callbacks.on_refresh;
        let on_install_all = callbacks.on_install_all;
        let on_remove_all = callbacks.on_remove_all;
        let on_install_one = std::rc::Rc::new(callbacks.on_install_one);
        let on_remove_one = std::rc::Rc::new(callbacks.on_remove_one);

        let toolbar = h_flex()
            .w_full()
            .min_h(px(26.0))
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("127.0.0.1:{port}")),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("agent-hooks-refresh")
                            .ghost()
                            .xsmall()
                            .disabled(busy)
                            .icon(IconName::RefreshCw)
                            .label("刷新")
                            .on_click(move |_, _, cx| on_refresh(cx)),
                    )
                    .child(
                        Button::new("agent-hooks-install-all")
                            .outline()
                            .xsmall()
                            .disabled(busy)
                            .label("全部写入")
                            .on_click(move |_, _, cx| on_install_all(cx)),
                    )
                    .child(
                        Button::new("agent-hooks-remove-all")
                            .ghost()
                            .xsmall()
                            .disabled(busy)
                            .label("全部清除")
                            .on_click(move |_, _, cx| on_remove_all(cx)),
                    ),
            );

        let mut rows = v_flex().w_full().gap_1p5();
        for agent in AgentKind::ALL {
            let info = hooks.iter().find(|h| h.agent() == agent);
            let (badge_label, tone, can_install, can_remove) = match info {
                Some(entry) => {
                    let st = entry.status();
                    let tone = status_tone(st);
                    let can_install = !matches!(st, HookStatus::DirNotFound);
                    let can_remove = matches!(st, HookStatus::Installed | HookStatus::PathChanged);
                    (st.badge_label(), tone, can_install, can_remove)
                }
                None => ("检测中…", BadgeTone::Neutral, false, false),
            };
            let install_cb = on_install_one.clone();
            let remove_cb = on_remove_one.clone();
            let id_prefix = agent.as_str();

            let row = h_flex()
                .w_full()
                .min_h(px(34.0))
                .px_2p5()
                .py_1()
                .rounded(cx.theme().radius)
                .bg(cx.theme().secondary.opacity(0.45))
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(cx.theme().foreground)
                                .child(agent.display_name()),
                        )
                        .child(status_badge(badge_label, tone, cx)),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new(SharedString::from(format!("agent-install-{id_prefix}")))
                                .outline()
                                .xsmall()
                                .disabled(busy || !can_install)
                                .label("写入")
                                .on_click(move |_, _, cx| install_cb(agent, cx)),
                        )
                        .child(
                            Button::new(SharedString::from(format!("agent-remove-{id_prefix}")))
                                .ghost()
                                .xsmall()
                                .disabled(busy || !can_remove)
                                .label("清除")
                                .on_click(move |_, _, cx| remove_cb(agent, cx)),
                        ),
                );

            rows = rows.child(row);
        }

        card = card.child(toolbar).child(rows);
    }

    card
}

const fn status_tone(status: &HookStatus) -> BadgeTone {
    match status {
        HookStatus::Installed => BadgeTone::Success,
        HookStatus::PathChanged => BadgeTone::Warning,
        HookStatus::InvalidJson(_) => BadgeTone::Danger,
        HookStatus::NotInstalled | HookStatus::DirNotFound => BadgeTone::Neutral,
    }
}
