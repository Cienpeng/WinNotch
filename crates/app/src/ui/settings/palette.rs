use gpui_kit::{BoxShadow, Hsla, point, px, rgba};

/// Cool-neutral page canvas background (`#F4F5F7` light / `#131417` dark).
pub(super) fn canvas_bg(is_dark: bool) -> Hsla {
    if is_dark {
        rgba(0x1314_17FF).into()
    } else {
        rgba(0xF4F5_F7FF).into()
    }
}

/// Subtle left navigation rail surface harmonizing with `canvas_bg`.
pub(super) fn nav_bg(is_dark: bool) -> Hsla {
    if is_dark {
        rgba(0x1719_1EFF).into()
    } else {
        rgba(0xECEE_F2FF).into()
    }
}

/// Hairline separator between navigation rail and content canvas.
pub(super) fn nav_divider(is_dark: bool) -> Hsla {
    if is_dark {
        rgba(0xFFFF_FF0F).into()
    } else {
        rgba(0x0F17_2A0F).into()
    }
}

/// Grouped white/elevated surface card background and subtle border.
pub(super) fn card_surface(is_dark: bool) -> (Hsla, Hsla) {
    if is_dark {
        (rgba(0x1B1D_22FF).into(), rgba(0xFFFF_FF12).into())
    } else {
        (rgba(0xFFFF_FFFF).into(), rgba(0x0F17_2A0F).into())
    }
}

/// Subtle elevation shadow giving grouped settings cards crisp separation on `#F4F5F7` / `#131417`.
pub(super) fn card_shadow(is_dark: bool) -> Vec<BoxShadow> {
    if is_dark {
        vec![BoxShadow {
            color: rgba(0x0000_0033).into(),
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(4.0),
            spread_radius: px(0.0),
            inset: false,
        }]
    } else {
        vec![
            BoxShadow {
                color: rgba(0x0F17_2A0A).into(),
                offset: point(px(0.0), px(1.0)),
                blur_radius: px(3.0),
                spread_radius: px(0.0),
                inset: false,
            },
            BoxShadow {
                color: rgba(0x0F17_2A06).into(),
                offset: point(px(0.0), px(1.0)),
                blur_radius: px(1.0),
                spread_radius: px(0.0),
                inset: false,
            },
        ]
    }
}

/// Soft container fill behind feature icons (`rgba(15,23,42,0.04)` / `rgba(255,255,255,0.06)`).
pub(super) fn icon_tile_bg(is_dark: bool) -> Hsla {
    if is_dark {
        rgba(0xFFFF_FF0F).into()
    } else {
        rgba(0x0F17_2A0A).into()
    }
}

/// Secondary charcoal icon & soft-button foreground (`#3F3F46` light / `#D4D4D8` dark).
pub(super) fn icon_charcoal(is_dark: bool) -> Hsla {
    if is_dark {
        rgba(0xD4D4_D8FF).into()
    } else {
        rgba(0x3F3F_46FF).into()
    }
}

/// Muted neutral icon/text color (`#A1A1AA` light / `#71717A` dark).
pub(super) fn icon_muted(is_dark: bool) -> Hsla {
    if is_dark {
        rgba(0x7171_7AFF).into()
    } else {
        rgba(0xA1A1_AAFF).into()
    }
}

/// Soft danger hover tint and foreground for ghost trash buttons and usage pills.
pub(super) fn danger_colors(is_dark: bool) -> (Hsla, Hsla, Hsla) {
    let hover_bg: Hsla = rgba(0xEF44_441A).into();
    let active_bg: Hsla = rgba(0xEF44_4429).into();
    let fg: Hsla = if is_dark {
        rgba(0xF871_71FF).into()
    } else {
        rgba(0xDC26_26FF).into()
    };
    (hover_bg, active_bg, fg)
}

/// Subtle red alert pill colors preserved for storage usage badges across light and dark themes.
pub(super) fn usage_badge_colors(is_dark: bool) -> (Hsla, Hsla) {
    if is_dark {
        (rgba(0xEF44_4429).into(), rgba(0xF871_71FF).into())
    } else {
        (rgba(0xEF44_441E).into(), rgba(0xDC26_26FF).into())
    }
}

/// Soft borderless secondary button fills (`rest`, `hover`, `active`).
pub(super) fn soft_button_fills(is_dark: bool) -> (Hsla, Hsla, Hsla) {
    if is_dark {
        (
            rgba(0xFFFF_FF12).into(),
            rgba(0xFFFF_FF1F).into(),
            rgba(0xFFFF_FF29).into(),
        )
    } else {
        (
            rgba(0x0F17_2A0D).into(),
            rgba(0x0F17_2A17).into(),
            rgba(0x0F17_2A1F).into(),
        )
    }
}
