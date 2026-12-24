use core_state::{AppCommand, AppConfig, EventBus, HoverAction};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::{App, FontWeight, IntoElement, ParentElement as _, Styled as _, div, px};

use super::components::{BadgeTone, page_header, section_card, status_badge};
use super::dispatch_command;

/// Renders the `刘海快捷栏` settings page linked automatically to `FeatureToggles`.
pub(super) fn render_hover_page(
    config: &AppConfig,
    event_bus: &EventBus,
    cx: &App,
) -> impl IntoElement {
    let features = config.features();
    let mut card = section_card(cx);
    for (idx, action) in HoverAction::ALL.into_iter().enumerate() {
        let available = action.is_available_under(features);
        let selected = config.hover().is_selected(action);
        let bus = event_bus.clone();
        let icon = action_icon(action);

        let mut row = h_flex()
            .w_full()
            .min_h(px(30.0))
            .items_center()
            .justify_between()
            .gap_3();
        if !available {
            row = row.opacity(0.55);
        }

        let mut title_row = h_flex().items_center().gap_2().child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().foreground)
                .child(action.label()),
        );
        if !available {
            title_row = title_row.child(status_badge("已关闭", BadgeTone::Warning, cx));
        }

        row = row.child(
            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_3()
                .child(
                    Checkbox::new(("hover-action", idx))
                        .checked(selected)
                        .disabled(!available)
                        .on_click(move |next, _, _| {
                            dispatch_command(
                                &bus,
                                AppCommand::SetHoverActionEnabled {
                                    action,
                                    enabled: *next,
                                },
                            );
                        }),
                )
                .child(
                    div()
                        .w(px(28.0))
                        .h(px(28.0))
                        .flex_shrink_0()
                        .rounded(cx.theme().radius)
                        .bg(cx.theme().secondary)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(icon).size_4().text_color(if available {
                            cx.theme().foreground
                        } else {
                            cx.theme().muted_foreground
                        })),
                )
                .child(title_row),
        );
        card = card.child(row);
    }

    v_flex()
        .w_full()
        .gap_4()
        .child(page_header("刘海快捷栏", cx))
        .child(card)
}

const fn action_icon(action: HoverAction) -> IconName {
    match action {
        HoverAction::Launcher => IconName::Search,
        HoverAction::Sidebar => IconName::PanelRightOpen,
        HoverAction::Settings => IconName::Settings,
    }
}
