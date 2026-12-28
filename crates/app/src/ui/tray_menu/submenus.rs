#[cfg(debug_assertions)]
use core_state::NotchState;
use core_state::{AppCommand, AvoidMode, IdleMode};
use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, MouseButton,
    ParentElement as _, SharedString, Styled as _, px, rgba,
};

use super::items::{
    CARD_PADDING, ROW_GAP, ROW_HEIGHT, SURFACE_BG, SURFACE_BORDER, popup_card_shadow, submenu_item,
};
use super::{TRAY_MENU_MAIN_HEIGHT, TRAY_MENU_SUBMENU_WIDTH, TrayMenuView};

#[cfg(debug_assertions)]
const DEBUG_OVERRIDES: [Option<NotchState>; 6] = [
    None,
    Some(NotchState::Idle),
    Some(NotchState::MediaPlaying),
    Some(NotchState::MediaPaused),
    Some(NotchState::MediaExpanded),
    Some(NotchState::Hidden),
];

#[cfg(debug_assertions)]
fn debug_override_label(override_state: Option<NotchState>) -> &'static str {
    match override_state {
        None => "真实 SMTC（默认）",
        Some(NotchState::Idle) => "Mock: 待机 (Idle)",
        Some(NotchState::MediaPlaying) => "Mock: 播放中 (MediaPlaying)",
        Some(NotchState::MediaPaused) => "Mock: 已暂停 (MediaPaused)",
        Some(NotchState::MediaExpanded) => "Mock: 悬停展开 (MediaExpanded)",
        Some(NotchState::Hidden) => "Mock: 隐藏 (Hidden)",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TraySubmenu {
    Avoid,
    Idle,
    #[cfg(debug_assertions)]
    Debug,
}

impl TraySubmenu {
    pub(super) fn anchor_top_px(self) -> f32 {
        let row_index = match self {
            Self::Avoid => 0,
            Self::Idle => 1,
            #[cfg(debug_assertions)]
            Self::Debug => 3,
        };
        let raw_top = (row_index as f32) * (ROW_HEIGHT + ROW_GAP);
        let item_count = match self {
            Self::Avoid => AvoidMode::ALL.len(),
            Self::Idle => IdleMode::ALL.len(),
            #[cfg(debug_assertions)]
            Self::Debug => DEBUG_OVERRIDES.len(),
        };
        let submenu_h = CARD_PADDING * 2.0
            + (item_count as f32) * 30.0
            + ((item_count.saturating_sub(1)) as f32) * 2.0;
        let max_top = (TRAY_MENU_MAIN_HEIGHT - submenu_h).max(0.0);
        raw_top.min(max_top)
    }
}

impl TrayMenuView {
    pub(super) fn render_submenu_card(
        &self,
        kind: TraySubmenu,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let items: Vec<AnyElement> = match kind {
            TraySubmenu::Avoid => AvoidMode::ALL
                .into_iter()
                .enumerate()
                .map(|(idx, mode)| {
                    let active = self.config.avoid_mode() == mode;
                    submenu_item(
                        SharedString::from(format!("tray-avoid-{idx}")),
                        mode.label(),
                        active,
                        cx.listener(move |this, _, _, _| {
                            this.dispatch_and_close(AppCommand::SetAvoidMode(mode));
                        }),
                    )
                })
                .collect(),
            TraySubmenu::Idle => IdleMode::ALL
                .into_iter()
                .enumerate()
                .map(|(idx, mode)| {
                    let active = self.config.idle_mode() == mode;
                    submenu_item(
                        SharedString::from(format!("tray-idle-{idx}")),
                        mode.label(),
                        active,
                        cx.listener(move |this, _, _, _| {
                            this.dispatch_and_close(AppCommand::SetIdleMode(mode));
                        }),
                    )
                })
                .collect(),
            #[cfg(debug_assertions)]
            TraySubmenu::Debug => DEBUG_OVERRIDES
                .into_iter()
                .enumerate()
                .map(|(idx, ov)| {
                    let active = self.debug_override == ov;
                    submenu_item(
                        SharedString::from(format!("tray-debug-{idx}")),
                        debug_override_label(ov),
                        active,
                        cx.listener(move |this, _, _, _| {
                            this.dispatch_and_close(AppCommand::SetDebugNotchOverride(ov));
                        }),
                    )
                })
                .collect(),
        };

        v_flex()
            .w(px(TRAY_MENU_SUBMENU_WIDTH))
            .p(px(5.0))
            .gap(px(2.0))
            .rounded(px(10.0))
            .bg(rgba(SURFACE_BG))
            .border_1()
            .border_color(rgba(SURFACE_BORDER))
            .shadow(popup_card_shadow())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
            .children(items)
            .into_any_element()
    }
}
