use core_state::{AppCommand, AppConfig, EventBus, FeatureId};
use gpui_kit::component::{ActiveTheme as _, IconName, h_flex, v_flex};
use gpui_kit::{
    App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use pet::{PetPose, all_skins};

use crate::theme::PET_SETTINGS_PREVIEW_SIZE;
use crate::ui::pet_canvas::render_pet_canvas;

use super::components::{feature_card_header, section_card, toggle_switch};
use super::dispatch_command;
use super::palette::{icon_tile_bg, nav_divider};

/// Renders the `桌面宠物` feature card with expandable music-slot toggle and live skin preview grid.
pub(super) fn render_pet_feature_card(
    config: &AppConfig,
    event_bus: &EventBus,
    cx: &App,
) -> impl IntoElement {
    let enabled = config.features().pet();
    let show_in_music = config.pet().show_in_music();
    let active_skin_id = config.pet().skin_id();

    let mut card = section_card(cx).child(feature_card_header(
        "feat-pet",
        IconName::Bot,
        FeatureId::Pet,
        enabled,
        event_bus,
        cx,
    ));

    if enabled {
        let is_dark = cx.theme().is_dark();
        let accent = cx.theme().primary;
        let tile_bg = icon_tile_bg(is_dark);
        let tile_border = nav_divider(is_dark);
        let music_bus = event_bus.clone();
        let skins = all_skins();
        let skin_grid = h_flex()
            .w_full()
            .flex_wrap()
            .gap_2()
            .children(skins.iter().map(|skin| {
                let is_selected = skin.id() == active_skin_id
                    || (skins.iter().all(|s| s.id() != active_skin_id)
                        && skin.id() == pet::default_skin().id());
                let skin_id = skin.id();
                let skin_bus = event_bus.clone();
                div()
                    .id(SharedString::from(format!("pet-skin-card-{skin_id}")))
                    .w(px(96.0))
                    .px_2()
                    .py_2()
                    .rounded(px(12.0))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if is_selected { accent } else { tile_border })
                    .bg(if is_selected {
                        accent.opacity(if is_dark { 0.16 } else { 0.08 })
                    } else {
                        tile_bg
                    })
                    .hover(move |s| {
                        s.border_color(accent.opacity(0.65))
                            .bg(accent.opacity(if is_dark { 0.12 } else { 0.06 }))
                    })
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .on_click(move |_, _, _| {
                        dispatch_command(&skin_bus, AppCommand::SetPetSkin(skin_id.to_owned()));
                    })
                    .child(render_pet_canvas(
                        skin_id,
                        PetPose::Idle,
                        0,
                        PET_SETTINGS_PREVIEW_SIZE,
                    ))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(if is_selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if is_selected {
                                accent
                            } else {
                                cx.theme().foreground
                            })
                            .child(skin.name()),
                    )
            }));

        let sub_section = v_flex()
            .w_full()
            .gap_3()
            .child(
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
                            .child("音乐播放时展示宠物"),
                    )
                    .child(toggle_switch(
                        "pet-show-in-music",
                        show_in_music,
                        false,
                        cx,
                        move |next| {
                            dispatch_command(&music_bus, AppCommand::SetPetShowInMusic(next));
                        },
                    )),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .child("宠物样式"),
                    )
                    .child(skin_grid),
            );

        card = card.child(sub_section);
    }

    card
}
