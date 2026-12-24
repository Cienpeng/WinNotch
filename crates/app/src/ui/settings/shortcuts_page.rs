use core_state::{AppCommand, AppConfig, EventBus, ShortcutId};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::components::{BadgeTone, page_header, section_card, setting_row, status_badge};
use super::dispatch_command;

type StartRecordFn = Box<dyn Fn(ShortcutId, &mut Window, &mut App) + 'static>;

/// Callbacks connecting `shortcuts_page` controls to `SettingsWindow` recording state.
pub(super) struct ShortcutPageCallbacks {
    pub(super) on_start_record: StartRecordFn,
    pub(super) on_reset_shortcuts: Box<dyn Fn(&mut App) + 'static>,
}

/// Renders the interactive `快捷键与数据` settings page with click-to-record hotkeys.
pub(super) fn render_shortcuts_page(
    config: &AppConfig,
    recording: Option<ShortcutId>,
    shortcut_error: Option<(ShortcutId, &str)>,
    event_bus: &EventBus,
    callbacks: ShortcutPageCallbacks,
    cx: &App,
) -> impl IntoElement {
    let features = config.features();
    let shortcuts_cfg = config.shortcuts();
    let bus_open = event_bus.clone();
    let bus_reset = event_bus.clone();

    let rows = [
        (ShortcutId::Launcher, features.launcher()),
        (ShortcutId::Sidebar, features.has_any_sidebar_feature()),
        (ShortcutId::PinWindow, features.pin_window()),
    ];

    let on_start_record = std::rc::Rc::new(callbacks.on_start_record);
    let on_reset_shortcuts = callbacks.on_reset_shortcuts;

    let mut shortcut_card = section_card(cx);
    for (idx, (id, active)) in rows.into_iter().enumerate() {
        let is_recording = recording == Some(id);
        let row_err = shortcut_error
            .filter(|(err_id, _)| *err_id == id)
            .map(|(_, msg)| msg);
        let (label, tone) = if active {
            ("已注册", BadgeTone::Success)
        } else {
            ("已停用", BadgeTone::Neutral)
        };
        let display_text = if is_recording {
            "请按下快捷键… (Esc 取消)".to_owned()
        } else {
            shortcuts_cfg.display(id)
        };
        let on_click_cb = on_start_record.clone();

        let capsule = div()
            .id(SharedString::from(format!("shortcut-record-{idx}")))
            .px(px(10.0))
            .py(px(4.0))
            .min_w(px(112.0))
            .rounded(cx.theme().radius)
            .cursor_pointer()
            .border_1()
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .bg(if is_recording {
                cx.theme().primary.opacity(0.1)
            } else {
                cx.theme().secondary
            })
            .border_color(if is_recording {
                cx.theme().primary
            } else {
                cx.theme().border
            })
            .text_color(if is_recording {
                cx.theme().primary
            } else {
                cx.theme().foreground
            })
            .hover(|s| {
                s.bg(if is_recording {
                    cx.theme().primary.opacity(0.14)
                } else {
                    cx.theme().secondary_hover
                })
                .border_color(cx.theme().primary.opacity(0.65))
            })
            .on_click(move |_, window, cx| on_click_cb(id, window, cx))
            .child(display_text);

        let mut left = v_flex().flex_1().min_w_0().gap(px(2.0)).child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().foreground)
                .child(id.label()),
        );
        if let Some(msg) = row_err {
            left = left.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(msg.to_owned()),
            );
        }

        let row = h_flex()
            .w_full()
            .min_h(px(28.0))
            .items_center()
            .justify_between()
            .gap_4()
            .child(left)
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .child(status_badge(label, tone, cx))
                    .child(capsule),
            );
        shortcut_card = shortcut_card.child(row);
    }

    let header = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(page_header("快捷键与数据", cx)),
        )
        .child(
            Button::new("shortcuts-reset-defaults")
                .outline()
                .xsmall()
                .icon(IconName::RotateCw)
                .label("恢复默认")
                .on_click(move |_, _, cx| on_reset_shortcuts(cx)),
        );

    v_flex()
        .w_full()
        .gap_4()
        .child(header)
        .child(shortcut_card)
        .child(
            section_card(cx)
                .child(setting_row(
                    "配置与数据目录",
                    Button::new("open-data-dir")
                        .outline()
                        .small()
                        .icon(IconName::FolderOpen)
                        .label("打开目录")
                        .on_click(move |_, _, _| {
                            dispatch_command(&bus_open, AppCommand::OpenDataDir);
                        })
                        .into_any_element(),
                    cx,
                ))
                .child(setting_row(
                    "恢复默认设置",
                    Button::new("reset-defaults")
                        .danger()
                        .small()
                        .icon(IconName::RotateCw)
                        .label("恢复默认")
                        .on_click(move |_, _, _| {
                            dispatch_command(&bus_reset, AppCommand::ResetConfigDefaults);
                        })
                        .into_any_element(),
                    cx,
                )),
        )
}
