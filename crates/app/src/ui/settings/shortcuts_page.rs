use std::rc::Rc;

use core_state::{AppCommand, AppConfig, EventBus, ShortcutId, ShortcutsConfig};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, BoxShadow, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, point, px, rgba,
};

use super::components::{
    BadgeTone, ghost_trash_button, page_header, section_card, setting_row, soft_action_button,
    status_badge,
};
use super::dispatch_command;

type StartRecordFn = Box<dyn Fn(ShortcutId, &mut Window, &mut App) + 'static>;
type ClearShortcutFn = Box<dyn Fn(ShortcutId, &mut App) + 'static>;

/// Callbacks connecting `shortcuts_page` controls to `SettingsWindow` recording state.
pub(super) struct ShortcutPageCallbacks {
    pub(super) on_start_record: StartRecordFn,
    pub(super) on_clear_shortcut: ClearShortcutFn,
    pub(super) on_reset_shortcuts: Box<dyn Fn(&mut App) + 'static>,
    pub(super) on_reset_all_config: Box<dyn Fn(&mut App) + 'static>,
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

    let on_start_record = Rc::new(callbacks.on_start_record);
    let on_clear_shortcut = Rc::new(callbacks.on_clear_shortcut);
    let on_reset_shortcuts = callbacks.on_reset_shortcuts;
    let on_reset_all_config = callbacks.on_reset_all_config;

    let mut global_card = section_card(cx);
    for id in ShortcutId::GLOBAL_ACTIONS {
        global_card = global_card.child(render_shortcut_row(
            id,
            id.is_enabled_under(features),
            shortcuts_cfg,
            recording,
            shortcut_error,
            &on_start_record,
            &on_clear_shortcut,
            cx,
        ));
    }

    let mut sidebar_card = section_card(cx).child(
        div()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(cx.theme().muted_foreground)
            .child("侧边栏功能直达"),
    );
    for id in ShortcutId::SIDEBAR_TABS {
        sidebar_card = sidebar_card.child(render_shortcut_row(
            id,
            id.is_enabled_under(features),
            shortcuts_cfg,
            recording,
            shortcut_error,
            &on_start_record,
            &on_clear_shortcut,
            cx,
        ));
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
        .child(soft_action_button(
            "shortcuts-reset-defaults",
            IconName::RotateCw,
            "恢复默认",
            move |_, cx| on_reset_shortcuts(cx),
            cx,
        ));

    v_flex()
        .w_full()
        .gap_4()
        .child(header)
        .child(global_card)
        .child(sidebar_card)
        .child(
            section_card(cx)
                .child(setting_row(
                    "配置与数据目录",
                    soft_action_button(
                        "open-data-dir",
                        IconName::FolderOpen,
                        "打开目录",
                        move |_, _| {
                            dispatch_command(&bus_open, AppCommand::OpenDataDir);
                        },
                        cx,
                    )
                    .into_any_element(),
                    cx,
                ))
                .child(setting_row(
                    "恢复默认设置",
                    Button::new("reset-defaults")
                        .danger()
                        .small()
                        .rounded(px(9.0))
                        .icon(IconName::RotateCw)
                        .label("恢复默认")
                        .on_click(move |_, _, cx| on_reset_all_config(cx))
                        .into_any_element(),
                    cx,
                )),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_shortcut_row(
    id: ShortcutId,
    active: bool,
    shortcuts_cfg: &ShortcutsConfig,
    recording: Option<ShortcutId>,
    shortcut_error: Option<(ShortcutId, &str)>,
    on_start_record: &Rc<StartRecordFn>,
    on_clear_shortcut: &Rc<ClearShortcutFn>,
    cx: &App,
) -> impl IntoElement {
    let is_dark = cx.theme().is_dark();
    let is_recording = recording == Some(id);
    let is_set = shortcuts_cfg.is_set(id);
    let is_registered = active && is_set;
    let row_err = shortcut_error
        .filter(|(err_id, _)| *err_id == id)
        .map(|(_, msg)| msg);
    let (label, tone) = if is_registered {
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

    let capsule = render_keycap_capsule(
        SharedString::from(format!("shortcut-record-{}", id.key())),
        display_text,
        is_recording,
        is_set,
        is_dark,
        cx.theme().primary,
        move |window, cx| on_click_cb(id, window, cx),
    );

    let clear_btn = ghost_trash_button(
        SharedString::from(format!("shortcut-clear-{}", id.key())),
        is_set,
        is_set.then_some("停用快捷键"),
        is_set.then(|| {
            let cb = on_clear_shortcut.clone();
            Box::new(move |_: &mut Window, cx: &mut App| {
                cb(id, cx);
            }) as Box<dyn Fn(&mut Window, &mut App)>
        }),
        cx,
    );

    let mut left = v_flex().flex_1().min_w_0().gap(px(2.0)).child(
        div()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .text_color(if active {
                cx.theme().foreground
            } else {
                cx.theme().muted_foreground
            })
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

    h_flex()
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
                .child(capsule)
                .child(clear_btn),
        )
}

/// Renders a crisp `28px` desktop keycap capsule for bound, unset, and recording states.
fn render_keycap_capsule(
    id: SharedString,
    display_text: String,
    is_recording: bool,
    is_set: bool,
    is_dark: bool,
    accent: Hsla,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (bg, border, fg, hover_bg, hover_border): (Hsla, Hsla, Hsla, Hsla, Hsla) = if is_recording {
        (
            accent.opacity(if is_dark { 0.14 } else { 0.08 }),
            accent,
            accent,
            accent.opacity(if is_dark { 0.20 } else { 0.12 }),
            accent,
        )
    } else if is_set {
        if is_dark {
            (
                rgba(0x2629_30FF).into(),
                rgba(0xFFFF_FF1A).into(),
                rgba(0xF4F4_F5FF).into(),
                rgba(0x2E32_3BFF).into(),
                accent.opacity(0.55),
            )
        } else {
            (
                rgba(0xF8FA_FCFF).into(),
                rgba(0x0F17_2A1A).into(),
                rgba(0x1818_1BFF).into(),
                rgba(0xF1F5_F9FF).into(),
                accent.opacity(0.45),
            )
        }
    } else if is_dark {
        (
            rgba(0xFFFF_FF0A).into(),
            rgba(0xFFFF_FF14).into(),
            rgba(0xA1A1_AAFF).into(),
            rgba(0xFFFF_FF12).into(),
            accent.opacity(0.45),
        )
    } else {
        (
            rgba(0x0F17_2A08).into(),
            rgba(0x0F17_2A14).into(),
            rgba(0xA1A1_AAFF).into(),
            rgba(0x0F17_2A0F).into(),
            accent.opacity(0.40),
        )
    };

    let bound_shadow = (is_set && !is_recording).then(|| {
        vec![BoxShadow {
            color: if is_dark {
                rgba(0x0000_0045).into()
            } else {
                rgba(0x0F17_2A0F).into()
            },
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(0.0),
            spread_radius: px(0.0),
            inset: false,
        }]
    });

    div()
        .id(id)
        .h(px(28.0))
        .px(px(10.0))
        .min_w(px(112.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .border_1()
        .border_color(border)
        .bg(bg)
        .when_some(bound_shadow, |el, shadow| el.shadow(shadow))
        .flex()
        .items_center()
        .justify_center()
        .whitespace_nowrap()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .hover(move |s| s.bg(hover_bg).border_color(hover_border))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(display_text)
}
