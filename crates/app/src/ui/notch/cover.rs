use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::{
    App, AsyncApp, Context, Image, IntoElement, ObjectFit, ParentElement as _, Styled as _,
    StyledImage as _, Task, div, img, px, rgba, svg,
};
use media_smtc::MediaSessionState;

use crate::theme::{
    notch_accent_playing, notch_album_bg, notch_album_ring, notch_text_muted, notch_text_primary,
};
use crate::ui::image_cache::{detect_image_format, downsample_if_needed};

use super::NotchView;

/// Cached GPUI `Image` wrapper synchronized with the active SMTC thumbnail bytes.
#[derive(Default)]
pub(super) struct CoverImageCache {
    key: Option<(usize, u64)>,
    pending_key: Option<(usize, u64)>,
    image: Option<Arc<Image>>,
    _decode_task: Option<Task<()>>,
}

impl CoverImageCache {
    /// Clears the cached cover artwork texture immediately.
    pub(super) fn clear(&mut self, cx: &mut App) {
        if let Some(old) = self.image.take() {
            old.remove_asset(cx);
        }
        self.key = None;
        self.pending_key = None;
        self._decode_task = None;
    }

    /// Updates the cached `Arc<Image>` synchronously (used by tests).
    #[allow(dead_code)]
    pub(super) fn sync(&mut self, session: &MediaSessionState, cx: &mut App) {
        let bytes = match session {
            MediaSessionState::Active(snapshot) => snapshot.thumbnail_bytes(),
            MediaSessionState::NoSession => None,
        };
        let Some(bytes) = bytes.filter(|b| !b.is_empty()) else {
            self.clear(cx);
            return;
        };

        let next_key = (bytes.len(), hash_bytes(bytes));
        if self.key == Some(next_key) {
            return;
        }

        if let Some(old) = self.image.take() {
            old.remove_asset(cx);
        }
        self.key = Some(next_key);
        self.pending_key = None;
        self._decode_task = None;
        if let Some(format) = detect_image_format(bytes) {
            let (fmt, data) = downsample_if_needed(format, bytes.to_vec(), 256);
            if !data.is_empty() {
                self.image = Some(Arc::new(Image::from_bytes(fmt, data)));
            }
        }
    }

    /// Decodes and downsamples SMTC cover artwork on a background executor to avoid UI thread stalls.
    pub(super) fn sync_async(
        &mut self,
        session: &MediaSessionState,
        cx: &mut Context<NotchView>,
    ) {
        let bytes = match session {
            MediaSessionState::Active(snapshot) => snapshot.thumbnail_bytes(),
            MediaSessionState::NoSession => None,
        };
        let Some(bytes) = bytes.filter(|b| !b.is_empty()) else {
            self.clear(cx);
            return;
        };

        let next_key = (bytes.len(), hash_bytes(bytes));
        if self.key == Some(next_key) || self.pending_key == Some(next_key) {
            return;
        }

        self.pending_key = Some(next_key);
        let owned = bytes.to_vec();
        self._decode_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            let decoded = cx
                .background_executor()
                .spawn(async move {
                    let format = detect_image_format(&owned)?;
                    let (fmt, data) = downsample_if_needed(format, owned, 256);
                    (!data.is_empty()).then_some((fmt, data))
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                if view.cover_cache.pending_key != Some(next_key) {
                    return;
                }
                view.cover_cache.pending_key = None;
                view.cover_cache.key = Some(next_key);
                if let Some(old) = view.cover_cache.image.take() {
                    old.remove_asset(cx);
                }
                if let Some((fmt, data)) = decoded {
                    view.cover_cache.image = Some(Arc::new(Image::from_bytes(fmt, data)));
                }
                view.cached_media.invalidate();
                cx.notify();
            });
        }));
    }

    /// Returns the currently decoded/cached cover `Image`, if available.
    pub(super) fn current(&self) -> Option<Arc<Image>> {
        self.image.clone()
    }
}

/// Renders rounded album artwork with graceful fallback placeholder and optional paused overlay.
pub(super) fn render_album_cover(
    cover: Option<Arc<Image>>,
    base_size_px: f32,
    playing: bool,
    show_pause_badge: bool,
    ui_scale: f32,
) -> impl IntoElement {
    let size_px = base_size_px * ui_scale;
    let radius = (size_px * 0.28).max(7.0);

    let mut frame = div()
        .relative()
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .rounded(px(radius))
        .overflow_hidden()
        .bg(notch_album_bg())
        .border_1()
        .border_color(notch_album_ring())
        .flex()
        .items_center()
        .justify_center();

    if let Some(image) = cover {
        frame = frame.child(
            img(image)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .opacity(if playing { 1.0 } else { 0.65 })
                .with_fallback(move || {
                    render_placeholder_inner(size_px, playing).into_any_element()
                }),
        );
    } else {
        frame = frame.child(render_placeholder_inner(size_px, playing));
    }

    if !playing && show_pause_badge {
        frame = frame.child(
            div()
                .absolute()
                .inset_0()
                .bg(rgba(0x00000055))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    svg()
                        .path(IconName::Pause.path())
                        .size(px(12.0 * ui_scale))
                        .text_color(notch_text_primary()),
                ),
        );
    }

    frame
}

fn render_placeholder_inner(size_px: f32, playing: bool) -> impl IntoElement {
    let accent = if playing {
        notch_accent_playing()
    } else {
        notch_text_muted()
    };
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(size_px * 0.48))
                .h(px(size_px * 0.48))
                .rounded_full()
                .bg(accent)
                .opacity(if playing { 0.85 } else { 0.45 }),
        )
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
#[path = "../../../../../tests/app/ui/notch/cover_tests.rs"]
mod tests;
