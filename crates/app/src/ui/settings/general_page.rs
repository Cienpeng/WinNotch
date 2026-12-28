use core_state::{AppCommand, AppConfig, AvoidMode, EventBus, IdleMode};
use gpui_kit::base::StepAction;
use gpui_kit::component::input::InputState;
use gpui_kit::component::v_flex;
use gpui_kit::{App, Entity, IntoElement, ParentElement as _, Styled as _, Window};

use super::components::{
    mode_select, page_header, scale_spinbox, section_card, setting_row, toggle_switch,
};
use super::{ModeSelectState, dispatch_command};

/// Renders the `常规与外观` settings page.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_general_page(
    config: &AppConfig,
    avoid_mode_select: &Entity<ModeSelectState<AvoidMode>>,
    idle_mode_select: &Entity<ModeSelectState<IdleMode>>,
    ui_scale_input: &Entity<InputState>,
    on_step_scale: impl Fn(StepAction, &mut Window, &mut App) + 'static,
    event_bus: &EventBus,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let bus_autostart = event_bus.clone();
    let bus_dark_mode = event_bus.clone();
    let bus_browser = event_bus.clone();

    v_flex()
        .w_full()
        .gap_4()
        .child(page_header("常规与外观", cx))
        .child(
            section_card(cx).child(setting_row(
                "开机自启",
                toggle_switch(
                    "set-autostart",
                    config.auto_start(),
                    false,
                    cx,
                    move |next| {
                        dispatch_command(&bus_autostart, AppCommand::SetAutoStart(next));
                    },
                )
                .into_any_element(),
                cx,
            )),
        )
        .child(
            section_card(cx)
                .child(setting_row(
                    "暗色模式",
                    toggle_switch(
                        "set-dark-mode",
                        config.dark_mode(),
                        false,
                        cx,
                        move |next| {
                            dispatch_command(&bus_dark_mode, AppCommand::SetDarkMode(next));
                        },
                    )
                    .into_any_element(),
                    cx,
                ))
                .child(setting_row(
                    "顶部防冲突模式",
                    mode_select("set-avoid", "顶部防冲突模式", avoid_mode_select, cx)
                        .into_any_element(),
                    cx,
                ))
                .child(setting_row(
                    "无音乐待机形态",
                    mode_select("set-idle", "无音乐待机形态", idle_mode_select, cx)
                        .into_any_element(),
                    cx,
                ))
                .child(setting_row(
                    "界面缩放",
                    scale_spinbox(ui_scale_input, on_step_scale, window, cx).into_any_element(),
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
                    cx,
                    move |next| {
                        dispatch_command(&bus_browser, AppCommand::SetIgnoreBrowserSessions(next));
                    },
                )
                .into_any_element(),
                cx,
            )),
        )
}
