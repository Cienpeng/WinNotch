use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::{
    App, ClickEvent, FontWeight, Image, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    px, relative, svg,
};

use crate::theme::{
    notch_accent_paused, notch_accent_playing, notch_control_bg, notch_control_hover_bg,
    notch_progress_track, notch_text_muted, notch_text_paused, notch_text_primary,
    notch_text_secondary,
};

use super::cover::render_album_cover;
use super::media_model::ActiveMediaDisplay;
use super::spectrum;

pub(super) type ClickCallback = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Action callbacks wired by `NotchView` into `MediaExpanded` interactive buttons.
pub(super) struct MediaControlHandlers {
    pub(super) on_prev: ClickCallback,
    pub(super) on_toggle_play: ClickCallback,
    pub(super) on_next: ClickCallback,
    pub(super) on_toggle_sidebar: ClickCallback,
}

/// Formats seconds into `M:SS` for playback progress display.
pub(super) fn format_mmss(total_secs: u32) -> String {
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}")
}

/// Renders the hover-expanded media card with track details, progress bar, transport, and sidebar trigger.
pub(super) fn render_media_expanded(
    media: &ActiveMediaDisplay,
    phase_secs: f32,
    playing: bool,
    ui_scale: f32,
    handlers: MediaControlHandlers,
) -> impl IntoElement {
    let clamped_elapsed_ms = if media.duration_ms == 0 {
        0
    } else {
        media.elapsed_ms.min(media.duration_ms)
    };
    let progress = if media.duration_ms == 0 {
        0.0
    } else {
        (clamped_elapsed_ms as f32 / media.duration_ms as f32).clamp(0.0, 1.0)
    };
    let elapsed_secs = (clamped_elapsed_ms / 1000) as u32;
    let total_label = if media.duration_ms == 0 {
        "--:--".to_owned()
    } else {
        format_mmss((media.duration_ms / 1000) as u32)
    };
    let accent = if playing {
        notch_accent_playing()
    } else {
        notch_accent_paused()
    };
    let status_text = if playing {
        format!("{} · 正在播放", media.artist)
    } else {
        format!("{} · 已暂停", media.artist)
    };

    div()
        .size_full()
        .flex()
        .flex_col()
        .justify_between()
        .px(px(14.0 * ui_scale))
        .pt(px(8.0 * ui_scale))
        .pb(px(12.0 * ui_scale))
        .child(render_header_row(
            media.cover_image.clone(),
            &media.title,
            &status_text,
            &media.expanded_detail,
            phase_secs,
            playing,
            ui_scale,
        ))
        .child(render_progress_row(
            elapsed_secs,
            &total_label,
            progress,
            accent,
            ui_scale,
        ))
        .child(render_transport_row(
            &media.source_label,
            playing,
            ui_scale,
            handlers,
        ))
}

fn render_header_row(
    cover: Option<Arc<Image>>,
    title: &SharedString,
    subtitle: &str,
    detail: &SharedString,
    phase_secs: f32,
    playing: bool,
    ui_scale: f32,
) -> impl IntoElement {
    let mut info_col = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(1.5 * ui_scale))
        .child(
            div()
                .truncate()
                .text_size(px(14.5 * ui_scale))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if playing {
                    notch_text_primary()
                } else {
                    notch_text_paused()
                })
                .child(title.clone()),
        )
        .child(
            div()
                .truncate()
                .text_size(px(11.5 * ui_scale))
                .text_color(notch_text_secondary())
                .child(subtitle.to_owned()),
        );

    if !detail.trim().is_empty() {
        info_col = info_col.child(
            div()
                .truncate()
                .text_size(px(11.0 * ui_scale))
                .text_color(notch_text_muted())
                .child(detail.clone()),
        );
    }

    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.0 * ui_scale))
        .child(render_album_cover(cover, 44.0, playing, false, ui_scale))
        .child(info_col)
        .child(spectrum::render_spectrum(phase_secs, playing, ui_scale))
}

fn render_progress_row(
    elapsed_secs: u32,
    total_label: &str,
    ratio: f32,
    accent: gpui_kit::Hsla,
    ui_scale: f32,
) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(9.0 * ui_scale))
        .child(
            div()
                .text_size(px(11.0 * ui_scale))
                .text_color(notch_text_muted())
                .child(format_mmss(elapsed_secs)),
        )
        .child(
            div()
                .flex_1()
                .h(px(4.0 * ui_scale))
                .rounded_full()
                .bg(notch_progress_track())
                .overflow_hidden()
                .child(div().h_full().w(relative(ratio)).rounded_full().bg(accent)),
        )
        .child(
            div()
                .text_size(px(11.0 * ui_scale))
                .text_color(notch_text_muted())
                .child(total_label.to_owned()),
        )
}

fn render_transport_row(
    source_label: &SharedString,
    playing: bool,
    ui_scale: f32,
    handlers: MediaControlHandlers,
) -> impl IntoElement {
    let play_icon = if playing {
        IconName::Pause
    } else {
        IconName::Play
    };

    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .w(px(74.0 * ui_scale))
                .truncate()
                .text_size(px(11.0 * ui_scale))
                .text_color(notch_text_muted())
                .child(source_label.clone()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(9.0 * ui_scale))
                .child(icon_pill_btn(
                    "notch-prev",
                    "Previous",
                    IconName::ChevronLeft,
                    32.0,
                    false,
                    ui_scale,
                    handlers.on_prev,
                ))
                .child(icon_pill_btn(
                    "notch-toggle-play",
                    "PlayPause",
                    play_icon,
                    42.0,
                    true,
                    ui_scale,
                    handlers.on_toggle_play,
                ))
                .child(icon_pill_btn(
                    "notch-next",
                    "Next",
                    IconName::ChevronRight,
                    32.0,
                    false,
                    ui_scale,
                    handlers.on_next,
                )),
        )
        .child({
            let on_toggle_sidebar = handlers.on_toggle_sidebar;
            div()
                .id("notch-open-sidebar")
                .cursor_pointer()
                .px(px(10.5 * ui_scale))
                .h(px(30.0 * ui_scale))
                .rounded_full()
                .bg(notch_control_bg())
                .hover(|s| s.bg(notch_control_hover_bg()))
                .flex()
                .items_center()
                .gap(px(5.0 * ui_scale))
                .text_size(px(11.5 * ui_scale))
                .text_color(notch_text_secondary())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |ev, window, cx| {
                    cx.stop_propagation();
                    tracing::debug!(
                        action = "ToggleSidebar",
                        "[notch-ui] control button clicked"
                    );
                    on_toggle_sidebar(ev, window, cx);
                })
                .child(
                    svg()
                        .path(IconName::PanelRightOpen.path())
                        .size(px(13.5 * ui_scale))
                        .text_color(notch_text_primary()),
                )
                .child("侧边栏")
        })
}

fn icon_pill_btn(
    id: &'static str,
    action_name: &'static str,
    icon: IconName,
    base_width: f32,
    primary: bool,
    ui_scale: f32,
    on_click: ClickCallback,
) -> impl IntoElement {
    let bg = if primary {
        notch_control_hover_bg()
    } else {
        notch_control_bg()
    };

    div()
        .id(id)
        .cursor_pointer()
        .w(px(base_width * ui_scale))
        .h(px(30.0 * ui_scale))
        .rounded_full()
        .bg(bg)
        .hover(|s| s.bg(notch_control_hover_bg()))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |ev, window, cx| {
            cx.stop_propagation();
            tracing::debug!(action = action_name, "[notch-ui] control button clicked");
            on_click(ev, window, cx);
        })
        .child(
            svg()
                .path(icon.path())
                .size(px((if primary { 16.0 } else { 14.5 }) * ui_scale))
                .text_color(notch_text_primary()),
        )
}

#[cfg(test)]
#[path = "../../../../../tests/app/ui/notch/controls_tests.rs"]
mod tests;
