use core_state::{AppCommand, EventBus, HoverAction};
use gpui_kit::assets::IconName;
use gpui_kit::{
    FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, svg,
};
use pet::PetViewState;
use win_platform::TelemetrySnapshot;

use crate::theme::{
    PET_NOTCH_SIZE, notch_control_bg, notch_control_hover_bg, notch_pet_accent, notch_text_muted,
    notch_text_primary, notch_text_secondary,
};
use crate::ui::common::ClickCallback;
use crate::ui::pet_canvas::render_pet_canvas;

use super::layout::send_command;

/// Bundled display props for the notch pet slot.
#[derive(Clone, Copy)]
pub(super) struct PetSlotProps<'a> {
    pub(super) enabled: bool,
    pub(super) skin_id: &'a str,
    pub(super) state: PetViewState,
}

/// Renders a clickable pixel pet slot without hover tooltip popups.
pub(super) fn render_clickable_pet(
    id: &'static str,
    pet: PetSlotProps<'_>,
    size: f32,
    on_click: ClickCallback,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .on_click(on_click)
        .child(render_pet_canvas(
            pet.skin_id,
            pet.state.pose(),
            pet.state.frame(),
            size,
        ))
}

/// Renders `IdleMode::MinimalNotch`: optional pet on left, centered local clock, and optional blackhole badge on right.
pub(super) fn render_idle_minimal(
    hhmm: (u8, u8),
    blackhole_count: usize,
    show_blackhole_badge: bool,
    pet: PetSlotProps<'_>,
    ui_scale: f32,
    on_pet_click: impl FnOnce() -> ClickCallback,
) -> impl IntoElement {
    let clock = format!("{:02}:{:02}", hhmm.0, hhmm.1);
    let side_w = 42.0 * ui_scale;

    let mut left_slot = div()
        .w(px(side_w))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_start();
    if pet.enabled {
        left_slot = left_slot.child(render_clickable_pet(
            "idle-minimal-pet",
            pet,
            PET_NOTCH_SIZE * ui_scale,
            on_pet_click(),
        ));
    }

    let mut right_slot = div()
        .w(px(side_w))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end();
    if show_blackhole_badge {
        right_slot = right_slot.child(render_blackhole_badge(blackhole_count, ui_scale));
    }

    let center_clock = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.5 * ui_scale))
        .font_weight(FontWeight::MEDIUM)
        .text_color(notch_text_primary())
        .whitespace_nowrap()
        .child(clock);

    div()
        .size_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0 * ui_scale))
        .px(px(14.0 * ui_scale))
        .pt(px(2.0 * ui_scale))
        .pb(px(3.0 * ui_scale))
        .child(left_slot)
        .child(center_clock)
        .child(right_slot)
}

/// Renders `IdleMode::SystemBar`: two-line centered clock + `CPU 08% · GPU 12% · RAM 42%`
/// (falling back to `CPU 08% · RAM 42%` when GPU metrics are unavailable) with fixed-width cells.
pub(super) fn render_idle_system_bar(
    hhmm: (u8, u8),
    telemetry: TelemetrySnapshot,
    blackhole_count: usize,
    show_blackhole_badge: bool,
    pet: PetSlotProps<'_>,
    ui_scale: f32,
    on_pet_click: impl FnOnce() -> ClickCallback,
) -> impl IntoElement {
    let clock = format!("{:02}:{:02}", hhmm.0, hhmm.1);
    let cpu_text = format!("CPU {:02}%", telemetry.cpu_percent.min(100));
    let mem_text = format!("RAM {:02}%", telemetry.mem_percent.min(100));
    let cell_w = px(50.0 * ui_scale);

    let side_w = 30.0 * ui_scale;
    let mut left_slot = div()
        .w(px(side_w))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_start();
    if pet.enabled {
        left_slot = left_slot.child(render_clickable_pet(
            "idle-sysbar-pet",
            pet,
            PET_NOTCH_SIZE * ui_scale,
            on_pet_click(),
        ));
    }

    let mut right_slot = div()
        .w(px(side_w))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end();
    if show_blackhole_badge {
        right_slot = right_slot.child(render_blackhole_badge(blackhole_count, ui_scale));
    }

    let mut stats_row = div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(4.0 * ui_scale))
        .text_size(px(10.0 * ui_scale))
        .line_height(px(12.5 * ui_scale))
        .text_color(notch_text_secondary())
        .font_family("Consolas")
        .whitespace_nowrap()
        .child(div().min_w(cell_w).flex().justify_center().child(cpu_text));

    if let Some(gpu_percent) = telemetry.gpu_percent {
        let gpu_text = format!("GPU {:02}%", gpu_percent.min(100));
        stats_row = stats_row
            .child(div().text_color(notch_text_muted()).child("·"))
            .child(div().min_w(cell_w).flex().justify_center().child(gpu_text));
    }

    stats_row = stats_row
        .child(div().text_color(notch_text_muted()).child("·"))
        .child(div().min_w(cell_w).flex().justify_center().child(mem_text));

    let center_col = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(1.5 * ui_scale))
        .child(
            div()
                .text_size(px(13.0 * ui_scale))
                .line_height(px(15.5 * ui_scale))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(notch_text_primary())
                .whitespace_nowrap()
                .child(clock),
        )
        .child(stats_row);

    div()
        .size_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0 * ui_scale))
        .px(px(12.0 * ui_scale))
        .pt(px(3.0 * ui_scale))
        .pb(px(4.0 * ui_scale))
        .child(left_slot)
        .child(center_col)
        .child(right_slot)
}

fn render_blackhole_badge(blackhole_count: usize, ui_scale: f32) -> impl IntoElement {
    let badge_icon_color = if blackhole_count > 0 {
        notch_pet_accent()
    } else {
        notch_text_muted()
    };
    let badge_text_color = if blackhole_count > 0 {
        notch_text_secondary()
    } else {
        notch_text_muted()
    };
    div()
        .flex()
        .items_center()
        .gap(px(4.0 * ui_scale))
        .child(
            svg()
                .path(IconName::Inbox.path())
                .size(px(13.0 * ui_scale))
                .text_color(badge_icon_color),
        )
        .child(
            div()
                .text_size(px(11.5 * ui_scale))
                .text_color(badge_text_color)
                .child(blackhole_count.to_string()),
        )
}

/// Renders the standby hover-expanded action bar containing only enabled [`HoverAction`] chips.
pub(super) fn render_idle_quick_bar(
    actions: &[HoverAction],
    ui_scale: f32,
    event_bus: &EventBus,
) -> impl IntoElement {
    let mut bar = div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0 * ui_scale))
        .px(px(10.0 * ui_scale))
        .pt(px(4.0 * ui_scale))
        .pb(px(6.0 * ui_scale));

    for action in actions {
        let bus = event_bus.clone();
        let (id, icon, cmd) = match action {
            HoverAction::Launcher => (
                "idle-launcher",
                IconName::Search,
                AppCommand::ToggleLauncher,
            ),
            HoverAction::Sidebar => (
                "idle-sidebar",
                IconName::PanelRightOpen,
                AppCommand::ToggleSidebar,
            ),
            HoverAction::Settings => (
                "idle-settings",
                IconName::Settings,
                AppCommand::OpenSettings,
            ),
        };
        bar = bar.child(quick_action_chip(
            id,
            icon,
            action.label(),
            ui_scale,
            Box::new(move |_, _, _| send_command(&bus, cmd.clone())),
        ));
    }

    bar
}

fn quick_action_chip(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    ui_scale: f32,
    on_click: ClickCallback,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .px(px(10.5 * ui_scale))
        .h(px(32.0 * ui_scale))
        .rounded_full()
        .bg(notch_control_bg())
        .hover(|s| s.bg(notch_control_hover_bg()))
        .flex()
        .items_center()
        .gap(px(5.0 * ui_scale))
        .on_click(on_click)
        .child(
            svg()
                .path(icon.path())
                .size(px(13.5 * ui_scale))
                .text_color(notch_text_primary()),
        )
        .child(
            div()
                .text_size(px(11.5 * ui_scale))
                .text_color(notch_text_secondary())
                .child(label),
        )
}
