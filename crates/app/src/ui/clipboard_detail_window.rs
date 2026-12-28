use std::time::Duration;

use core_state::{AppCommand, EventBus};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::{
    App, AsyncApp, ClickEvent, Context, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement, KeyBinding, ParentElement as _, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, Window, WindowControlArea, actions, div,
    point, px, transparent_black,
};

use crate::state::AppRuntime;
use crate::ui::sidebar::{ToolbarButtonTone, render_toolbar_icon_button};

const DETAIL_KEY_CONTEXT: &str = "ClipboardDetail";
const COPY_FEEDBACK_DURATION: Duration = Duration::from_millis(1600);

pub(crate) const CLIPBOARD_DETAIL_WIDTH: f32 = 560.0;
pub(crate) const CLIPBOARD_DETAIL_HEIGHT: f32 = 460.0;

actions!(clipboard_detail, [CloseClipboardDetailWindow]);

/// Registers keyboard shortcuts scoped to `clipboard_detail_win` (`Esc` to close).
pub(crate) fn init_keybindings(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "escape",
        CloseClipboardDetailWindow,
        Some(DETAIL_KEY_CONTEXT),
    )]);
}

/// Centered single-instance scrollable full-text preview window for long clipboard entries.
pub(crate) struct ClipboardDetailWindow {
    raw_text: SharedString,
    display_text: SharedString,
    char_count: usize,
    event_bus: EventBus,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    copied: bool,
    _copy_feedback_task: Option<Task<()>>,
}

impl ClipboardDetailWindow {
    pub(crate) fn new(text: String, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            raw_text: SharedString::default(),
            display_text: SharedString::default(),
            char_count: 0,
            event_bus: cx.global::<AppRuntime>().event_bus(),
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            copied: false,
            _copy_feedback_task: None,
        };
        view.apply_text(text);
        view
    }

    pub(crate) fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.apply_text(text);
        cx.notify();
    }

    pub(crate) fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    fn apply_text(&mut self, text: String) {
        self.char_count = text.chars().count();
        if text.contains('\r') {
            let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
            self.raw_text = SharedString::from(text);
            self.display_text = SharedString::from(normalized);
        } else {
            let shared = SharedString::from(text);
            self.display_text = shared.clone();
            self.raw_text = shared;
        }
        self.copied = false;
        self._copy_feedback_task = None;
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
    }

    fn request_close(&self) {
        let _ = self
            .event_bus
            .send_command(AppCommand::CloseClipboardDetail);
    }

    fn copy_full_text(&mut self, cx: &mut Context<Self>) {
        let payload = self.raw_text.to_string();
        self._copy_feedback_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            let Ok(rx) = win_platform::write_text_to_clipboard_async(payload) else {
                return;
            };
            let Ok(Ok(())) = rx.await else {
                return;
            };
            let _ = this.update(cx, |v, cx| {
                v.copied = true;
                cx.notify();
            });
            cx.background_executor().timer(COPY_FEEDBACK_DURATION).await;
            let _ = this.update(cx, |v, cx| {
                v.copied = false;
                cx.notify();
            });
        }));
    }
}

impl Render for ClipboardDetailWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let is_dark = theme.is_dark();
        let header_bg = if is_dark {
            theme.group_box
        } else {
            theme.secondary.opacity(0.45)
        };
        let (bg, border, fg, muted, danger) = (
            theme.background,
            theme.border,
            theme.foreground,
            theme.muted_foreground,
            theme.danger,
        );
        let copy_btn = if self.copied {
            render_toolbar_icon_button(
                "cb-detail-copy",
                IconName::Check,
                28.0,
                13.0,
                false,
                true,
                ToolbarButtonTone::Success,
                "已复制",
                None,
                cx,
            )
        } else {
            render_toolbar_icon_button(
                "cb-detail-copy",
                IconName::Copy,
                28.0,
                13.0,
                true,
                false,
                ToolbarButtonTone::Accent,
                "复制全文",
                Some(Box::new(cx.listener(|this, _, _, cx| {
                    this.copy_full_text(cx);
                }))
                    as Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>),
                cx,
            )
        };
        let close_hover_bg = danger.opacity(if is_dark { 0.22 } else { 0.14 });
        let close_hover_border = danger.opacity(if is_dark { 0.45 } else { 0.35 });
        let close_active_bg = danger.opacity(if is_dark { 0.32 } else { 0.22 });
        let close_active_border = danger.opacity(0.50);
        let close_btn = div()
            .id("cb-detail-close")
            .w(px(28.0))
            .h(px(28.0))
            .flex_shrink_0()
            .rounded_full()
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .border_color(transparent_black())
            .text_color(muted.opacity(0.80))
            .hover(move |s| {
                s.bg(close_hover_bg)
                    .border_color(close_hover_border)
                    .text_color(danger)
            })
            .active(move |s| {
                s.bg(close_active_bg)
                    .border_color(close_active_border)
                    .text_color(danger)
            })
            .tooltip(|window, cx| Tooltip::new("关闭").build(window, cx))
            .on_click(cx.listener(|this, _, _, _| this.request_close()))
            .child(Icon::new(IconName::WindowClose).size(px(13.0)));

        let header = h_flex()
            .w_full()
            .h(px(44.0))
            .flex_shrink_0()
            .items_center()
            .px_4()
            .gap_2()
            .bg(header_bg)
            .border_b_1()
            .border_color(border)
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("文本详情"),
                    )
                    .child(
                        div()
                            .px_2()
                            .py(px(2.0))
                            .rounded_full()
                            .bg(theme.muted)
                            .text_size(px(11.0))
                            .text_color(muted)
                            .child(format!("{} 字", format_thousands(self.char_count))),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1p5()
                    .child(copy_btn)
                    .child(close_btn),
            );

        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .child(
                div()
                    .id("clipboard-detail-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .px_5()
                    .py_4()
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .overflow_x_hidden()
                            .whitespace_normal()
                            .text_sm()
                            .line_height(px(22.0))
                            .text_color(fg)
                            .child(self.display_text.clone()),
                    ),
            )
            .child(Scrollbar::vertical(&self.scroll_handle));

        v_flex()
            .size_full()
            .overflow_hidden()
            .key_context(DETAIL_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(
                cx.listener(|this, _: &CloseClipboardDetailWindow, _, _| this.request_close()),
            )
            .bg(bg)
            .text_color(fg)
            .child(header)
            .child(body)
    }
}

fn format_thousands(value: usize) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
