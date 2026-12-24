use anyhow::{Context as _, Result};
#[cfg(debug_assertions)]
use core_state::NotchState;
use core_state::{AppCommand, AppConfig, AvoidMode, EventBus, FeatureToggles, IdleMode, UiScale};
use tray_icon::menu::{
    CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

const TRAY_ICON_SIZE: u32 = 32;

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

/// Owns the Windows system tray icon and synchronizes menu state with `AppState`.
pub(crate) struct TrayController {
    _tray_icon: TrayIcon,
    avoid_items: Vec<(AvoidMode, CheckMenuItem)>,
    idle_items: Vec<(IdleMode, CheckMenuItem)>,
    scale_items: Vec<(UiScale, CheckMenuItem)>,
    #[cfg(debug_assertions)]
    debug_overrides: Vec<(Option<NotchState>, CheckMenuItem)>,
    toggle_launcher: MenuItem,
    toggle_sidebar: MenuItem,
}

impl TrayController {
    /// Creates the system tray icon, builds its context menu, and wires `MenuEvent` routing.
    ///
    /// Must be called on the main UI thread where the Windows message loop runs.
    pub(crate) fn new(
        event_bus: EventBus,
        initial_config: &AppConfig,
        #[cfg(debug_assertions)] initial_debug_override: Option<NotchState>,
    ) -> Result<Self> {
        let menu = Menu::new();

        let (avoid_submenu, avoid_items) = build_check_submenu(
            "防冲突模式",
            &AvoidMode::ALL,
            initial_config.avoid_mode(),
            |m| m.label(),
        )?;
        let (idle_submenu, idle_items) = build_check_submenu(
            "待机形态",
            &IdleMode::ALL,
            initial_config.idle_mode(),
            |m| m.label(),
        )?;
        let (scale_submenu, scale_items) = build_check_submenu(
            "界面缩放",
            &UiScale::ALL,
            initial_config.ui_scale(),
            |s| s.label(),
        )?;
        #[cfg(debug_assertions)]
        let (debug_submenu, debug_overrides) = build_check_submenu(
            "Debug 状态切换",
            &DEBUG_OVERRIDES,
            initial_debug_override,
            debug_override_label,
        )?;

        let toggle_launcher = MenuItem::new(
            "快捷搜索 (Alt+Space)",
            initial_config.features().launcher(),
            None,
        );
        let toggle_sidebar = MenuItem::new(
            "打开侧边栏 (Alt+\\)",
            initial_config.features().has_any_sidebar_feature(),
            None,
        );
        let open_settings = MenuItem::new("设置", true, None);
        let quit_item = MenuItem::new("退出", true, None);
        let sep_top = PredefinedMenuItem::separator();
        let sep_bottom = PredefinedMenuItem::separator();

        let mut entries: Vec<&dyn IsMenuItem> = vec![&avoid_submenu, &idle_submenu, &scale_submenu];
        #[cfg(debug_assertions)]
        entries.push(&debug_submenu);
        entries.extend_from_slice(&[
            &sep_top,
            &toggle_launcher,
            &toggle_sidebar,
            &open_settings,
            &sep_bottom,
            &quit_item,
        ]);
        menu.append_items(&entries)
            .context("failed to populate tray menu")?;

        let ids = TrayMenuIds {
            avoid_items: collect_ids(&avoid_items),
            idle_items: collect_ids(&idle_items),
            scale_items: collect_ids(&scale_items),
            #[cfg(debug_assertions)]
            debug_overrides: collect_ids(&debug_overrides),
            toggle_launcher: toggle_launcher.id().clone(),
            toggle_sidebar: toggle_sidebar.id().clone(),
            open_settings: open_settings.id().clone(),
            quit: quit_item.id().clone(),
        };

        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event| {
            if let Some(cmd) = ids.command_for(&event.id)
                && let Err(err) = event_bus.send_command(cmd)
            {
                tracing::warn!(?err, "failed to dispatch tray menu command");
            }
        })));

        let icon = build_tray_icon()?;
        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("WinNotch")
            .with_icon(icon)
            .build()
            .context("failed to create system tray icon")?;

        Ok(Self {
            _tray_icon: tray_icon,
            avoid_items,
            idle_items,
            scale_items,
            #[cfg(debug_assertions)]
            debug_overrides,
            toggle_launcher,
            toggle_sidebar,
        })
    }

    /// Updates checkmarks for the active conflict-avoidance mode.
    pub(crate) fn sync_avoid_mode(&self, active: AvoidMode) {
        sync_check_items(&self.avoid_items, active);
    }

    /// Updates checkmarks for the active idle display mode.
    pub(crate) fn sync_idle_mode(&self, active: IdleMode) {
        sync_check_items(&self.idle_items, active);
    }

    /// Updates checkmarks for the active discrete UI scale preset.
    pub(crate) fn sync_ui_scale(&self, active: UiScale) {
        sync_check_items(&self.scale_items, active);
    }

    /// Updates checkmarks for the active debug override (or live SMTC mode when `None`).
    #[cfg(debug_assertions)]
    pub(crate) fn sync_debug_override(&self, active: Option<NotchState>) {
        sync_check_items(&self.debug_overrides, active);
    }

    /// Updates the sidebar menu item label to reflect open/closed state.
    pub(crate) fn sync_sidebar_open(&self, open: bool) {
        let label = if open {
            "隐藏侧边栏 (Alt+\\)"
        } else {
            "打开侧边栏 (Alt+\\)"
        };
        self.toggle_sidebar.set_text(label);
    }

    /// Enables or disables launcher and sidebar menu entries to reflect active feature toggles.
    pub(crate) fn sync_feature_toggles(&self, features: &FeatureToggles) {
        self.toggle_launcher.set_enabled(features.launcher());
        self.toggle_sidebar
            .set_enabled(features.has_any_sidebar_feature());
    }
}

fn build_check_submenu<T: Copy + PartialEq>(
    title: &str,
    variants: &[T],
    active: T,
    label_of: impl Fn(T) -> &'static str,
) -> Result<(Submenu, Vec<(T, CheckMenuItem)>)> {
    let items: Vec<(T, CheckMenuItem)> = variants
        .iter()
        .copied()
        .map(|v| (v, CheckMenuItem::new(label_of(v), true, v == active, None)))
        .collect();
    let refs: Vec<&dyn IsMenuItem> = items
        .iter()
        .map(|(_, item)| item as &dyn IsMenuItem)
        .collect();
    let submenu = Submenu::with_items(title, true, &refs)
        .with_context(|| format!("failed to build submenu: {title}"))?;
    Ok((submenu, items))
}

fn collect_ids<T: Copy>(items: &[(T, CheckMenuItem)]) -> Vec<(T, MenuId)> {
    items
        .iter()
        .map(|(v, item)| (*v, item.id().clone()))
        .collect()
}

fn sync_check_items<T: PartialEq>(items: &[(T, CheckMenuItem)], active: T) {
    for (variant, item) in items {
        item.set_checked(*variant == active);
    }
}

#[derive(Clone)]
struct TrayMenuIds {
    avoid_items: Vec<(AvoidMode, MenuId)>,
    idle_items: Vec<(IdleMode, MenuId)>,
    scale_items: Vec<(UiScale, MenuId)>,
    #[cfg(debug_assertions)]
    debug_overrides: Vec<(Option<NotchState>, MenuId)>,
    toggle_launcher: MenuId,
    toggle_sidebar: MenuId,
    open_settings: MenuId,
    quit: MenuId,
}

impl TrayMenuIds {
    fn command_for(&self, id: &MenuId) -> Option<AppCommand> {
        if let Some((mode, _)) = self.avoid_items.iter().find(|(_, item_id)| item_id == id) {
            Some(AppCommand::SetAvoidMode(*mode))
        } else if let Some((mode, _)) = self.idle_items.iter().find(|(_, item_id)| item_id == id) {
            Some(AppCommand::SetIdleMode(*mode))
        } else if let Some((scale, _)) = self.scale_items.iter().find(|(_, item_id)| item_id == id)
        {
            Some(AppCommand::SetUiScale(*scale))
        } else if *id == self.toggle_launcher {
            Some(AppCommand::ToggleLauncher)
        } else if *id == self.toggle_sidebar {
            Some(AppCommand::ToggleSidebar)
        } else if *id == self.open_settings {
            Some(AppCommand::OpenSettings)
        } else if *id == self.quit {
            Some(AppCommand::Quit)
        } else {
            #[cfg(debug_assertions)]
            if let Some((override_state, _)) = self
                .debug_overrides
                .iter()
                .find(|(_, item_id)| item_id == id)
            {
                return Some(AppCommand::SetDebugNotchOverride(*override_state));
            }
            None
        }
    }
}

fn generate_tray_rgba() -> Vec<u8> {
    let size = TRAY_ICON_SIZE as usize;
    let mut rgba = vec![0_u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let idx = (y * size + x) * 4;
            let in_pill = (4..28).contains(&x) && (8..24).contains(&y);
            let on_border = in_pill && (x == 4 || x == 27 || y == 8 || y == 23);
            let in_notch_dot = (13..19).contains(&x) && (14..18).contains(&y);
            if on_border || in_notch_dot {
                rgba[idx..idx + 4].copy_from_slice(&[240, 244, 248, 255]);
            } else if in_pill {
                rgba[idx..idx + 4].copy_from_slice(&[18, 20, 24, 255]);
            }
        }
    }
    rgba
}

fn build_tray_icon() -> Result<Icon> {
    #[cfg(target_os = "windows")]
    match win_platform::load_tray_icon_handle() {
        Ok(hicon) => return Ok(Icon::from_handle(hicon)),
        Err(err) => {
            tracing::warn!(
                ?err,
                "failed to load embedded tray icon resource; falling back to generated RGBA"
            );
        }
    }
    let rgba = generate_tray_rgba();
    Icon::from_rgba(rgba, TRAY_ICON_SIZE, TRAY_ICON_SIZE).context("failed to build RGBA tray icon")
}

#[cfg(test)]
#[path = "../../../tests/app/tray_tests.rs"]
mod tests;
