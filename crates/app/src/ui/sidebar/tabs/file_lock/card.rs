use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::{
    App, ClickEvent, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    px,
};
use win_platform::{LockingProcess, TerminateError};

pub(super) type ProcessActionFn = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Renders one airy locking-process card aligned with the `贴一贴` visual style.
pub(super) fn render_process_card(
    process: &LockingProcess,
    terminate_error: Option<&TerminateError>,
    terminating: bool,
    on_terminate: ProcessActionFn,
    cx: &App,
) -> impl IntoElement + use<> {
    let pid = process.pid;
    let card_id = SharedString::from(format!("fl-card-{pid}"));
    let kill_id = SharedString::from(format!("fl-kill-{pid}"));
    let group_name = SharedString::from(format!("fl-grp-{pid}"));

    let is_dark = cx.theme().is_dark();
    let card_bg = if is_dark {
        cx.theme().secondary.opacity(0.72)
    } else {
        cx.theme().background
    };
    let border = cx.theme().border.opacity(0.65);
    let hover_border = cx.theme().border;
    let fg = cx.theme().foreground.opacity(0.88);
    let muted = cx.theme().muted_foreground;
    let danger = cx.theme().danger;
    let secondary_bg = cx.theme().secondary;

    let name = process.name.clone();
    let pid_label = format!("PID {pid}");
    let is_critical = process.is_critical;

    let error_badge = terminate_error.map(|err| {
        let label = match err {
            TerminateError::AccessDenied => "需管理员权限",
            TerminateError::ProtectedProcess => "受保护进程",
            TerminateError::NotFound => "进程已退出",
            TerminateError::Failed(_) => "结束失败",
        };
        div()
            .px_2()
            .py(px(1.5))
            .rounded_full()
            .bg(danger.opacity(0.12))
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(danger)
            .child(label)
    });

    let mut left = v_flex().flex_1().min_w_0().gap(px(3.0)).child(
        div()
            .text_size(px(13.0))
            .line_height(px(18.0))
            .font_weight(FontWeight::NORMAL)
            .text_color(fg)
            .truncate()
            .child(name),
    );

    let mut meta_row = h_flex()
        .items_center()
        .gap_2()
        .child(div().text_size(px(11.0)).text_color(muted).child(pid_label));
    if let Some(badge) = error_badge {
        meta_row = meta_row.child(badge);
    }
    left = left.child(meta_row);

    let right = if is_critical {
        div()
            .flex_shrink_0()
            .px_2()
            .py(px(2.0))
            .rounded_full()
            .bg(secondary_bg.opacity(if is_dark { 0.7 } else { 0.85 }))
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(muted)
            .child("系统进程")
            .into_any_element()
    } else {
        let mut kill_btn = div()
            .id(kill_id)
            .w(px(24.0))
            .h(px(24.0))
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(if terminating {
                muted.opacity(0.35)
            } else {
                muted.opacity(0.38)
            })
            .child(Icon::new(IconName::OctagonX).size(px(14.0)));

        if !terminating {
            kill_btn = kill_btn
                .cursor_pointer()
                .group_hover(group_name.clone(), move |s| {
                    s.text_color(muted.opacity(0.9))
                })
                .hover(move |s| s.bg(danger.opacity(0.12)).text_color(danger))
                .active(move |s| s.bg(danger.opacity(0.20)).text_color(danger))
                .tooltip(|window, cx| Tooltip::new("结束进程").build(window, cx))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(on_terminate);
        }

        kill_btn.into_any_element()
    };

    h_flex()
        .id(card_id)
        .group(group_name)
        .w_full()
        .items_center()
        .justify_between()
        .gap_2()
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(border)
        .bg(card_bg)
        .hover(move |s| s.border_color(hover_border))
        .child(left)
        .child(right)
}
