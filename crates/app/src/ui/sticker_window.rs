use std::sync::Arc;

use core_state::AppCommand;
use gpui_kit::{
    App, Context, FocusHandle, Image, InteractiveElement as _, IntoElement, KeyBinding,
    MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, ParentElement as _, Pixels, Point,
    Render, ScrollEvent, Styled as _, StyledImage as _, Window, actions, div, img, px, rgba, size,
};
use sticker_board::{STICKER_MAX_ZOOM_EDGE, STICKER_MIN_EDGE, compute_scaled_window_size};

use crate::state::AppRuntime;

const STICKER_KEY_CONTEXT: &str = "StickerWindow";
const DRAG_THRESHOLD_PX: f32 = 4.0;
const OPACITY_STEP: f32 = 0.08;
const ZOOM_FACTOR: f32 = 1.10;

actions!(sticker_window, [CloseSticker]);

/// Registers keyboard shortcuts scoped to floating sticker windows (`Esc` to close).
pub(crate) fn init_keybindings(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "escape",
        CloseSticker,
        Some(STICKER_KEY_CONTEXT),
    )]);
}

/// Minimal borderless, always-on-top floating reference image view.
pub(crate) struct StickerWindowView {
    id: String,
    image: Arc<Image>,
    img_size: (u32, u32),
    current_long_edge: f32,
    opacity: f32,
    hwnd: isize,
    uses_direct_comp: bool,
    pending_drag_origin: Option<Point<Pixels>>,
    focus_handle: FocusHandle,
}

impl StickerWindowView {
    /// Creates a sticker window view backed by a pre-loaded GPUI [`Image`].
    pub(crate) fn new(
        id: String,
        image: Arc<Image>,
        img_size: (u32, u32),
        initial_long_edge: f32,
        hwnd: isize,
        uses_direct_comp: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.on_release(|view: &mut Self, cx: &mut App| {
            view.image.clone().remove_asset(cx);
        })
        .detach();
        Self {
            id,
            image,
            img_size: (img_size.0.max(1), img_size.1.max(1)),
            current_long_edge: initial_long_edge.clamp(STICKER_MIN_EDGE, STICKER_MAX_ZOOM_EDGE),
            opacity: 1.0,
            hwnd,
            uses_direct_comp,
            pending_drag_origin: None,
            focus_handle: cx.focus_handle(),
        }
    }

    pub(crate) fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    fn request_close(&self, cx: &mut Context<Self>) {
        let bus = cx.global::<AppRuntime>().event_bus();
        if let Err(err) = bus.send_command(AppCommand::CloseStickerWindow(self.id.clone())) {
            tracing::warn!(?err, "[sticker-win] failed to dispatch close command");
        }
    }

    fn handle_mouse_down(&mut self, ev: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if ev.click_count >= 2 {
            self.pending_drag_origin = None;
            self.request_close(cx);
            return;
        }
        w.focus(&self.focus_handle, cx);
        self.pending_drag_origin = Some(ev.position);
    }

    fn handle_mouse_move(&mut self, ev: &MouseMoveEvent) {
        let Some(origin) = self.pending_drag_origin else {
            return;
        };
        if ev.pressed_button != Some(MouseButton::Left) {
            self.pending_drag_origin = None;
            return;
        }
        let d = (ev.position.x.as_f32() - origin.x.as_f32())
            .hypot(ev.position.y.as_f32() - origin.y.as_f32());
        if d >= DRAG_THRESHOLD_PX {
            self.pending_drag_origin = None;
            if self.hwnd != 0 {
                win_platform::start_window_drag(self.hwnd);
            }
        }
    }

    fn handle_scroll(&mut self, ev: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let dy = ev.delta.pixel_delta(px(20.0)).y.as_f32();
        if dy.abs() < f32::EPSILON {
            return;
        }
        let up = dy > 0.0;
        if ev.modifiers.control {
            let factor = if up { ZOOM_FACTOR } else { 1.0 / ZOOM_FACTOR };
            let next =
                (self.current_long_edge * factor).clamp(STICKER_MIN_EDGE, STICKER_MAX_ZOOM_EDGE);
            if (next - self.current_long_edge).abs() < 0.5 {
                return;
            }
            self.current_long_edge = next;
            let (w, h) = compute_scaled_window_size(
                self.img_size.0,
                self.img_size.1,
                next,
                STICKER_MIN_EDGE,
                STICKER_MAX_ZOOM_EDGE,
            );
            window.resize(size(px(w), px(h)));
            cx.notify();
            return;
        }
        let delta = if up { OPACITY_STEP } else { -OPACITY_STEP };
        let next = win_platform::clamp_sticker_opacity(self.opacity + delta);
        if (next - self.opacity).abs() < f32::EPSILON {
            return;
        }
        self.opacity = next;
        if self.hwnd != 0 {
            win_platform::set_window_opacity(self.hwnd, next);
        }
        if self.uses_direct_comp {
            cx.notify();
        }
    }
}

impl Render for StickerWindowView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let opacity = if self.uses_direct_comp {
            self.opacity
        } else {
            1.0
        };
        let clear_drag = cx.listener(|this, _, _, _| this.pending_drag_origin = None);
        let clear_drag_out = cx.listener(|this, _, _, _| this.pending_drag_origin = None);
        div()
            .id("sticker-floating-root")
            .size_full()
            .relative()
            .overflow_hidden()
            .key_context(STICKER_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .opacity(opacity)
            .cursor_grab()
            .border_1()
            .border_color(rgba(0x8888_8866))
            .on_action(cx.listener(|this, _: &CloseSticker, _, cx| this.request_close(cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, w, cx| this.handle_mouse_down(ev, w, cx)),
            )
            .on_mouse_move(
                cx.listener(|this, ev: &MouseMoveEvent, _, _| this.handle_mouse_move(ev)),
            )
            .on_mouse_up(MouseButton::Left, clear_drag)
            .on_mouse_up_out(MouseButton::Left, clear_drag_out)
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, w, cx| this.handle_scroll(ev, w, cx)))
            .child(
                img(self.image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            )
    }
}
