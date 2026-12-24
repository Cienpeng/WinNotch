use agent_status::AgentHookInfo;
use core_state::{AppCommand, AppConfig, EventBus, FeatureId};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputState, NumberInput};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, IntoElement, ParentElement as _, Styled as _, div, px,
};

use super::CacheStats;
use super::agent_card::AgentHookCallbacks;
use super::components::{
    BadgeTone, format_bytes, page_header, section_card, status_badge, toggle_switch, usage_row,
};
use super::dispatch_command;

/// Renders the `功能模块` settings page with minimal toggle cards and unified usage rows.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_features_page(
    config: &AppConfig,
    stats: &CacheStats,
    agent_hooks: &[AgentHookInfo],
    agent_busy: bool,
    clipboard_max_items_input: &Entity<InputState>,
    clipboard_image_cache_mb_input: &Entity<InputState>,
    event_bus: &EventBus,
    on_refresh_stats: impl Fn(&mut App) + 'static,
    agent_callbacks: AgentHookCallbacks,
    cx: &App,
) -> impl IntoElement {
    let features = config.features();

    let lyrics_footer = {
        let bus = event_bus.clone();
        let meta = match stats.lyrics_count {
            Some(count) => format!("{count} 首 · {}", format_bytes(stats.lyrics_bytes)),
            None => "统计中…".to_owned(),
        };
        usage_row("clear-lyrics", meta, cx, move || {
            dispatch_command(&bus, AppCommand::ClearLyricsCache);
        })
    };

    let blackhole_footer = {
        let bus = event_bus.clone();
        let meta = match stats.blackhole_count {
            Some(count) => format!("{count} 项 · {}", format_bytes(stats.blackhole_bytes)),
            None => "统计中…".to_owned(),
        };
        usage_row("clear-blackhole", meta, cx, move || {
            dispatch_command(&bus, AppCommand::ClearBlackholeHistory);
        })
    };

    let sticky_note_footer = {
        let bus = event_bus.clone();
        let meta = match stats.sticky_note_count {
            Some(count) => format!("{count} 条 · {}", format_bytes(stats.sticky_note_bytes)),
            None => "统计中…".to_owned(),
        };
        usage_row("clear-sticky-notes", meta, cx, move || {
            dispatch_command(&bus, AppCommand::ClearStickyNotes);
        })
    };

    let sticker_board_footer = {
        let bus = event_bus.clone();
        let meta = match stats.sticker_board_count {
            Some(count) => format!("{count} 张 · {}", format_bytes(stats.sticker_board_bytes)),
            None => "统计中…".to_owned(),
        };
        usage_row("clear-sticker-board", meta, cx, move || {
            dispatch_command(&bus, AppCommand::ClearStickerBoard);
        })
    };

    let clipboard_footer = {
        let bus = event_bus.clone();
        let enabled = features.clipboard();
        let meta = match stats.clipboard_count {
            Some(count) => format!("{count} 条 · {}", format_bytes(stats.clipboard_bytes)),
            None => "统计中…".to_owned(),
        };
        v_flex()
            .w_full()
            .gap_2p5()
            .child(inline_number_row(
                "最多保存条数",
                "剪贴板最多保存条数",
                clipboard_max_items_input,
                "条",
                !enabled,
                cx,
            ))
            .child(inline_number_row(
                "图像缓存上限",
                "剪贴板图像缓存上限",
                clipboard_image_cache_mb_input,
                "MB",
                !enabled,
                cx,
            ))
            .child(usage_row("clear-clipboard", meta, cx, move || {
                dispatch_command(&bus, AppCommand::ClearClipboardHistory);
            }))
            .into_any_element()
    };

    let everything_footer = {
        let (label, tone) = match stats.everything_running {
            Some(true) => ("Everything 已连接", BadgeTone::Success),
            Some(false) => ("Everything 未运行", BadgeTone::Warning),
            None => ("检测中…", BadgeTone::Neutral),
        };
        h_flex()
            .w_full()
            .min_h(px(26.0))
            .items_center()
            .justify_between()
            .child(status_badge(label, tone, cx))
            .child(
                Button::new("refresh-everything-status")
                    .ghost()
                    .xsmall()
                    .icon(IconName::RefreshCw)
                    .label("刷新")
                    .on_click(move |_, _, cx| on_refresh_stats(cx)),
            )
            .into_any_element()
    };

    v_flex()
        .w_full()
        .gap_3()
        .child(page_header("功能模块", cx))
        .child(feature_card(
            "feat-media",
            IconName::Play,
            FeatureId::MediaLyrics,
            features.media_lyrics(),
            Some(lyrics_footer),
            event_bus,
            cx,
        ))
        .child(feature_card(
            "feat-blackhole",
            IconName::Inbox,
            FeatureId::Blackhole,
            features.blackhole(),
            Some(blackhole_footer),
            event_bus,
            cx,
        ))
        .child(feature_card(
            "feat-pin",
            IconName::WindowRestore,
            FeatureId::PinWindow,
            features.pin_window(),
            None,
            event_bus,
            cx,
        ))
        .child(feature_card(
            "feat-sticky-note",
            IconName::StickyNote,
            FeatureId::StickyNote,
            features.sticky_note(),
            Some(sticky_note_footer),
            event_bus,
            cx,
        ))
        .child(feature_card(
            "feat-file-lock",
            IconName::FileLock,
            FeatureId::FileLock,
            features.file_lock(),
            None,
            event_bus,
            cx,
        ))
        .child(feature_card(
            "feat-sticker-board",
            IconName::Images,
            FeatureId::StickerBoard,
            features.sticker_board(),
            Some(sticker_board_footer),
            event_bus,
            cx,
        ))
        .child(feature_card(
            "feat-clipboard",
            IconName::Copy,
            FeatureId::Clipboard,
            features.clipboard(),
            Some(clipboard_footer),
            event_bus,
            cx,
        ))
        .child(feature_card(
            "feat-launcher",
            IconName::Search,
            FeatureId::Launcher,
            features.launcher(),
            Some(everything_footer),
            event_bus,
            cx,
        ))
        .child(super::pet_card::render_pet_feature_card(
            config, event_bus, cx,
        ))
        .child(super::agent_card::render_agent_card(
            config,
            agent_hooks,
            agent_busy,
            event_bus,
            agent_callbacks,
            cx,
        ))
}

fn feature_card(
    switch_id: &'static str,
    icon: IconName,
    feature: FeatureId,
    enabled: bool,
    footer: Option<AnyElement>,
    event_bus: &EventBus,
    cx: &App,
) -> impl IntoElement {
    let bus = event_bus.clone();
    let mut card = section_card(cx).child(
        h_flex()
            .w_full()
            .min_h(px(32.0))
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .w(px(30.0))
                            .h(px(30.0))
                            .flex_shrink_0()
                            .rounded(cx.theme().radius)
                            .bg(cx.theme().secondary)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(icon).size_4().text_color(if enabled {
                                cx.theme().primary
                            } else {
                                cx.theme().muted_foreground
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .child(feature.label()),
                    ),
            )
            .child(toggle_switch(switch_id, enabled, false, move |next| {
                dispatch_command(
                    &bus,
                    AppCommand::SetFeatureEnabled {
                        feature,
                        enabled: next,
                    },
                );
            })),
    );
    if let Some(footer) = footer {
        card = card.child(footer);
    }
    card
}

fn inline_number_row(
    title: &'static str,
    accessibility_label: &'static str,
    state: &Entity<InputState>,
    unit: &'static str,
    disabled: bool,
    cx: &App,
) -> impl IntoElement {
    h_flex()
        .w_full()
        .min_h(px(26.0))
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().foreground)
                .child(title),
        )
        .child(
            div().w(px(120.0)).flex_shrink_0().child(
                NumberInput::new(state)
                    .xsmall()
                    .disabled(disabled)
                    .accessibility_label(accessibility_label)
                    .suffix(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .pr_1()
                            .child(unit),
                    ),
            ),
        )
}
