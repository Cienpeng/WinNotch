use gpui_kit::{
    FontWeight, Hsla, IntoElement, ParentElement as _, SharedString, Styled as _, div,
    linear_color_stop, linear_gradient, px, transparent_black,
};

use crate::theme::{
    MEDIA_BODY_PAD_X, MEDIA_COL_GAP, MEDIA_COVER_SIZE, MEDIA_ORIG_FONT_SIZE,
    MEDIA_ORIG_FONT_WEIGHT, MEDIA_ORIG_LINE_HEIGHT, MEDIA_SIDE_SLOT_WIDTH, MEDIA_TRANS_FONT_SIZE,
    MEDIA_TRANS_FONT_WEIGHT, MEDIA_TRANS_LINE_HEIGHT, PET_NOTCH_SIZE, notch_surface_bg,
    notch_text_muted, notch_text_paused, notch_text_primary, notch_text_secondary,
};

use super::controls::ClickCallback;
use super::cover::render_album_cover;
use super::idle_view::{PetSlotProps, render_clickable_pet};
use super::marquee::{MarqueeFrame, MarqueeLayout};
use super::media_model::ActiveMediaDisplay;
use super::spectrum;

const FADE_EDGE_WIDTH: f32 = 14.0;

/// Step 1.3 mock track metadata displayed until Step 1.4 connects live SMTC sessions.
#[cfg(debug_assertions)]
#[derive(Debug, Clone, Copy)]
pub(super) struct MockTrackInfo {
    pub(super) title: &'static str,
    pub(super) artist: &'static str,
    pub(super) duration_secs: u32,
}

/// Step 1.3 bilingual mock lyric entry with original line and translation.
#[cfg(debug_assertions)]
#[derive(Debug, Clone, Copy)]
pub(super) struct MockLyricLine {
    pub(super) original: &'static str,
    pub(super) translation: &'static str,
}

#[cfg(debug_assertions)]
pub(super) const MOCK_TRACK: MockTrackInfo = MockTrackInfo {
    title: "밤편지 (Through the Night)",
    artist: "IU",
    duration_secs: 253,
};

#[cfg(debug_assertions)]
pub(super) const MOCK_LYRICS: &[MockLyricLine] = &[
    MockLyricLine {
        original: "이 밤 그날의 반딧불을",
        translation: "今夜 我将那天的萤火虫",
    },
    MockLyricLine {
        original: "당신의 창 가까이 보낼게요",
        translation: "悄悄送到你的窗边",
    },
    MockLyricLine {
        original: "사랑한다는 말이에요",
        translation: "那便是我说爱你的方式",
    },
    MockLyricLine {
        original: "나 우리의 첫 입맞춤을 떠올려",
        translation: "我想起了我们的初吻",
    },
    MockLyricLine {
        original: "그럼 언제든 눈을 감고 가장 먼 곳으로 가요",
        translation: "无论何时只要闭上双眼 就去往最遥远的地方",
    },
    MockLyricLine {
        original: "난 파도가 머물던 모래 위에 적힌 글씨처럼",
        translation: "就像海浪停留过的沙滩上写下的字迹一样",
    },
];

/// Self-contained Step 1.3 mock playback & lyric rotation state.
#[cfg(debug_assertions)]
#[derive(Debug, Clone, Copy)]
pub(super) struct MockPlaybackState {
    lyric_index: usize,
    elapsed_secs: u32,
    pub(super) expanded_playing: bool,
}

#[cfg(debug_assertions)]
impl Default for MockPlaybackState {
    fn default() -> Self {
        Self {
            lyric_index: 0,
            elapsed_secs: 42,
            expanded_playing: true,
        }
    }
}

#[cfg(debug_assertions)]
impl MockPlaybackState {
    pub(super) fn lyric_index(&self) -> usize {
        self.lyric_index % MOCK_LYRICS.len()
    }

    pub(super) fn current_lyric(&self) -> &'static MockLyricLine {
        &MOCK_LYRICS[self.lyric_index % MOCK_LYRICS.len()]
    }

    pub(super) fn elapsed_secs(&self) -> u32 {
        self.elapsed_secs
    }

    pub(super) fn advance_secs(&mut self, delta_secs: u32) {
        self.lyric_index = (self.lyric_index + 1) % MOCK_LYRICS.len();
        self.elapsed_secs = (self.elapsed_secs + delta_secs) % MOCK_TRACK.duration_secs.max(1);
    }

    pub(super) fn step_prev(&mut self) {
        self.lyric_index = self
            .lyric_index
            .checked_sub(1)
            .unwrap_or(MOCK_LYRICS.len() - 1);
        self.elapsed_secs = self.elapsed_secs.saturating_sub(15);
    }

    pub(super) fn step_next(&mut self) {
        self.advance_secs(15);
    }
}

/// Renders the compact 3-column active media notch: spectrum (or pet) + 2-line marquee info + album art.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_compact_media(
    media: &ActiveMediaDisplay,
    marquee: MarqueeFrame,
    phase_secs: f32,
    playing: bool,
    show_pet: bool,
    pet: PetSlotProps<'_>,
    ui_scale: f32,
    on_pet_click: impl FnOnce() -> ClickCallback,
) -> impl IntoElement {
    let orig_color = if playing {
        notch_text_primary()
    } else {
        notch_text_paused()
    };
    let trans_color = if playing {
        notch_text_secondary()
    } else {
        notch_text_muted()
    };

    let mut text_col = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(2.5 * ui_scale))
        .child(render_marquee_line(
            &media.primary_line,
            MEDIA_ORIG_FONT_SIZE * ui_scale,
            MEDIA_ORIG_LINE_HEIGHT * ui_scale,
            MEDIA_ORIG_FONT_WEIGHT,
            orig_color,
            marquee.box_w,
            marquee.original,
            ui_scale,
        ));

    if let Some(translation) = media.secondary_line.as_ref() {
        text_col = text_col.child(render_marquee_line(
            translation,
            MEDIA_TRANS_FONT_SIZE * ui_scale,
            MEDIA_TRANS_LINE_HEIGHT * ui_scale,
            MEDIA_TRANS_FONT_WEIGHT,
            trans_color,
            marquee.box_w,
            marquee.translation,
            ui_scale,
        ));
    }

    let left_slot = if show_pet {
        div()
            .w(px(MEDIA_SIDE_SLOT_WIDTH * ui_scale))
            .h(px(26.0 * ui_scale))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(render_clickable_pet(
                "media-slot-pet",
                pet,
                (PET_NOTCH_SIZE + 2.0) * ui_scale,
                on_pet_click(),
            ))
    } else {
        div()
            .flex_shrink_0()
            .child(spectrum::render_spectrum(phase_secs, playing, ui_scale))
    };

    div()
        .size_full()
        .flex()
        .items_center()
        .gap(px(MEDIA_COL_GAP * ui_scale))
        .px(px(MEDIA_BODY_PAD_X * ui_scale))
        .pt(px(5.0 * ui_scale))
        .pb(px(7.0 * ui_scale))
        .child(left_slot)
        .child(text_col)
        .child(render_album_cover(
            media.cover_image.clone(),
            MEDIA_COVER_SIZE,
            playing,
            true,
            ui_scale,
        ))
}

#[allow(clippy::too_many_arguments)]
fn render_marquee_line(
    text: &SharedString,
    font_size: f32,
    line_height: f32,
    weight: FontWeight,
    color: Hsla,
    box_w: f32,
    layout: MarqueeLayout,
    ui_scale: f32,
) -> impl IntoElement {
    let label = div()
        .whitespace_nowrap()
        .text_size(px(font_size))
        .line_height(px(line_height))
        .font_weight(weight)
        .text_color(color)
        .child(text.clone());
    let mut row = div()
        .relative()
        .w(px(box_w))
        .h(px(line_height))
        .overflow_hidden()
        .flex()
        .items_center();
    if !layout.needs_scroll {
        return row.justify_center().child(label);
    }

    let fade_w = (FADE_EDGE_WIDTH * ui_scale).min(box_w * 0.25);
    let left_alpha = (layout.offset_x / 8.0).clamp(0.0, 1.0);
    let right_alpha = ((layout.overflow_x - layout.offset_x) / 8.0).clamp(0.0, 1.0);
    row = row.child(
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(-layout.offset_x))
            .flex()
            .items_center()
            .child(label),
    );
    if left_alpha > 0.01 {
        row = row.child(render_edge_mask(true, fade_w, left_alpha));
    }
    if right_alpha > 0.01 {
        row = row.child(render_edge_mask(false, fade_w, right_alpha));
    }
    row
}

fn render_edge_mask(left_side: bool, fade_w: f32, alpha: f32) -> impl IntoElement {
    let bg = notch_surface_bg().opacity(alpha);
    let (c0, c1) = if left_side {
        (bg, transparent_black())
    } else {
        (transparent_black(), bg)
    };
    let mask = div()
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(fade_w))
        .bg(linear_gradient(
            90.0,
            linear_color_stop(c0, 0.0),
            linear_color_stop(c1, 1.0),
        ));
    if left_side {
        mask.left_0()
    } else {
        mask.right_0()
    }
}
