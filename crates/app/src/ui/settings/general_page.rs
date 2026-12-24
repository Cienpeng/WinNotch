use core_state::{AppCommand, AppConfig, AvoidMode, EventBus, IdleMode, UiScale};
use gpui_kit::component::v_flex;
use gpui_kit::{App, IntoElement, ParentElement as _, Styled as _};

use super::components::{page_header, section_card, segmented_options, setting_row, toggle_switch};
use super::dispatch_command;

/// Renders the `常规与外观` settings page.
pub(super) fn render_general_page(
    config: &AppConfig,
    event_bus: &EventBus,
    cx: &App,
) -> impl IntoElement {
    let bus_autostart = event_bus.clone();
    let bus_avoid = event_bus.clone();
    let bus_idle = event_bus.clone();
    let bus_scale = event_bus.clone();
    let bus_browser = event_bus.clone();

    v_flex()
        .w_full()
        .gap_4()
        .child(page_header("常规与外观", cx))
        .child(
            section_card(cx).child(setting_row(
                "开机自启",
                toggle_switch("set-autostart", config.auto_start(), false, move |next| {
                    dispatch_command(&bus_autostart, AppCommand::SetAutoStart(next));
                })
                .into_any_element(),
                cx,
            )),
        )
        .child(
            section_card(cx)
                .child(setting_row(
                    "顶部防冲突模式",
                    segmented_options(
                        "set-avoid",
                        &AvoidMode::ALL,
                        config.avoid_mode(),
                        AvoidMode::label,
                        move |mode| dispatch_command(&bus_avoid, AppCommand::SetAvoidMode(mode)),
                        cx,
                    )
                    .into_any_element(),
                    cx,
                ))
                .child(setting_row(
                    "无音乐待机形态",
                    segmented_options(
                        "set-idle",
                        &IdleMode::ALL,
                        config.idle_mode(),
                        IdleMode::label,
                        move |mode| dispatch_command(&bus_idle, AppCommand::SetIdleMode(mode)),
                        cx,
                    )
                    .into_any_element(),
                    cx,
                ))
                .child(setting_row(
                    "界面缩放",
                    segmented_options(
                        "set-scale",
                        &UiScale::ALL,
                        config.ui_scale(),
                        UiScale::label,
                        move |scale| dispatch_command(&bus_scale, AppCommand::SetUiScale(scale)),
                        cx,
                    )
                    .into_any_element(),
                    cx,
                )),
        )
        .child(
            section_card(cx).child(setting_row(
                "忽略浏览器媒体会话",
                toggle_switch(
                    "set-ignore-browser",
                    config.ignore_browser_sessions(),
                    false,
                    move |next| {
                        dispatch_command(&bus_browser, AppCommand::SetIgnoreBrowserSessions(next));
                    },
                )
                .into_any_element(),
                cx,
            )),
        )
}
