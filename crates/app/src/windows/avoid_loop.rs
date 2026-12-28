use std::time::{Duration, Instant};

use core_state::{NotchAvoidStage, NotchState};
use gpui_kit::{App, AsyncApp, BorrowAppContext as _};
use win_platform::{
    AvoidDecision, AvoidInput, AvoidStateMachine, ForegroundState, GHOST_PROXIMITY_PAD_LOGICAL_PX,
    MonitorInfo, PhysicalRect, WindowController as _, WindowsController, centered_top_drag_hotzone,
    query_foreground_state,
};

use crate::state::AppRuntime;
use crate::theme::{BLACKHOLE_DROP_SIZE, NOTCH_CANVAS_HEIGHT, NOTCH_CANVAS_WIDTH, notch_hit_width};
use crate::windows::notch_window::redock_notch_window;

const AVOID_ACTIVE_INTERVAL: Duration = Duration::from_millis(20);
const AVOID_IDLE_INTERVAL: Duration = Duration::from_millis(65);
const AVOID_HIDDEN_INTERVAL: Duration = Duration::from_millis(250);
const MONITOR_REFRESH_INTERVAL: Duration = Duration::from_secs(1);
const MONITOR_HIDDEN_REFRESH_INTERVAL: Duration = Duration::from_secs(2);
const FOREGROUND_REFRESH_INTERVAL: Duration = Duration::from_millis(200);
const FOREGROUND_HIDDEN_REFRESH_INTERVAL: Duration = Duration::from_millis(400);
const ACTIVE_TOP_BAND_LOGICAL_PX: f32 = 160.0;

#[derive(PartialEq, Eq)]
struct ZoneCacheKey {
    win_rect: Option<PhysicalRect>,
    synced_hit_rect: Option<PhysicalRect>,
    anchor_size: (i32, i32),
    stage: NotchAvoidStage,
    ui_scale_bits: u32,
    notch_hidden: bool,
}

/// Spawns the low-overhead pointer and foreground polling loop for `notch_win`.
pub(crate) fn spawn_avoid_loop(cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        let mut machine = AvoidStateMachine::new();
        let mut last_decision: Option<AvoidDecision> = None;
        let mut cached_monitor: Option<MonitorInfo> = None;
        let mut cached_zone_key: Option<ZoneCacheKey> = None;
        let mut cached_zones: Option<(PhysicalRect, PhysicalRect, PhysicalRect, PhysicalRect)> =
            None;
        let mut last_monitor_refresh: Option<Instant> = None;
        let mut last_fg_refresh: Option<Instant> = None;
        let mut cached_fg = ForegroundState::default();
        let mut next_sleep = AVOID_ACTIVE_INTERVAL;
        let controller = WindowsController;

        loop {
            cx.background_executor().timer(next_sleep).await;
            let now = Instant::now();

            let (
                quitting,
                notch_hwnd,
                mode,
                notch_hidden,
                current_stage,
                ole_drag_active,
                drop_hub_enabled,
                ui_scale,
                win_rect,
                mut synced_hit_rect,
                anchor_size,
            ) = cx.update(|app_cx| {
                let runtime = app_cx.global::<AppRuntime>();
                let state = runtime.state();
                let config = state.config();
                let features = config.features();
                let has_drop_hub =
                    features.blackhole() || features.file_lock() || features.sticker_board();
                (
                    runtime.is_quitting(),
                    runtime.notch_platform_handle(),
                    config.avoid_mode(),
                    state.notch_state() == NotchState::Hidden,
                    state.avoid_stage(),
                    state.is_blackhole_drag_active(),
                    has_drop_hub,
                    config.ui_scale_factor(),
                    runtime.notch_window_rect(),
                    runtime.notch_hit_rect(),
                    runtime.notch_anchor_size(),
                )
            });

            if quitting {
                break;
            }
            let Some(hwnd) = notch_hwnd else {
                continue;
            };

            let is_quiescent_hidden = (notch_hidden
                || current_stage == NotchAvoidStage::FullscreenHidden)
                && !ole_drag_active;
            let monitor_interval = if is_quiescent_hidden {
                MONITOR_HIDDEN_REFRESH_INTERVAL
            } else {
                MONITOR_REFRESH_INTERVAL
            };
            let mut current_win_rect = win_rect;
            let need_monitor_refresh = cached_monitor.is_none()
                || last_monitor_refresh
                    .is_none_or(|t| now.saturating_duration_since(t) >= monitor_interval);
            if need_monitor_refresh {
                last_monitor_refresh = Some(now);
                match win_platform::monitor_for_window(hwnd)
                    .or_else(|_| win_platform::primary_monitor())
                {
                    Ok(mut info) => {
                        let expected =
                            info.top_center_rect(NOTCH_CANVAS_WIDTH, NOTCH_CANVAS_HEIGHT);
                        let measured = win_platform::window_physical_rect(hwnd).ok();
                        let needs_redock = measured.is_none_or(|r| r != expected);
                        if needs_redock {
                            let (redocked_mon, redocked_rect) = redock_notch_window(hwnd);
                            if let Some(m) = redocked_mon {
                                info = m;
                            }
                            current_win_rect = redocked_rect;
                        } else {
                            current_win_rect = measured;
                        }
                        let prev_mon = cached_monitor;
                        let prev_win = win_rect;
                        cached_monitor = Some(info);
                        let mon_changed = prev_mon != Some(info);
                        let rect_changed = current_win_rect != prev_win;
                        if mon_changed || rect_changed {
                            let synced_rect = current_win_rect;
                            synced_hit_rect = cx.update(|app_cx| {
                                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                                    runtime.set_notch_monitor(info);
                                    if let Some(rect) = synced_rect {
                                        runtime.set_notch_window_rect(rect);
                                    }
                                    runtime.notch_hit_rect()
                                })
                            });
                        }
                    }
                    Err(err) => tracing::debug!(?err, "failed to refresh monitor info"),
                }
            }
            let Some(monitor) = cached_monitor else {
                continue;
            };

            let Ok(pointer) = win_platform::query_pointer_snapshot() else {
                continue;
            };
            let fg_interval = if is_quiescent_hidden {
                FOREGROUND_HIDDEN_REFRESH_INTERVAL
            } else {
                FOREGROUND_REFRESH_INTERVAL
            };
            let skip_fg_query = notch_hidden && !ole_drag_active && !drop_hub_enabled;
            if !skip_fg_query
                && last_fg_refresh.is_none_or(|t| now.saturating_duration_since(t) >= fg_interval)
            {
                last_fg_refresh = Some(now);
                cached_fg = query_foreground_state().unwrap_or_default();
            }
            let fullscreen = cached_fg.fullscreen;
            let maximized = cached_fg.maximized;

            let zone_key = ZoneCacheKey {
                win_rect: current_win_rect,
                synced_hit_rect,
                anchor_size: (anchor_size.0.round() as i32, anchor_size.1.round() as i32),
                stage: current_stage,
                ui_scale_bits: ui_scale.to_bits(),
                notch_hidden,
            };
            let (hit_rect, proximity_rect, top_hotzone, drop_zone_rect) = if cached_zone_key
                .as_ref()
                == Some(&zone_key)
                && let Some(zones) = cached_zones
            {
                zones
            } else {
                let anchor_rect = if notch_hidden {
                    PhysicalRect::new(0, 0, 0, 0)
                } else if let Some(w_rect) = current_win_rect {
                    w_rect.centered_top_subrect(
                        monitor.logical_to_physical(anchor_size.0),
                        monitor.logical_to_physical(anchor_size.1),
                    )
                } else {
                    monitor.top_center_rect(anchor_size.0, anchor_size.1)
                };
                let hit_rect = if notch_hidden {
                    PhysicalRect::new(0, 0, 0, 0)
                } else {
                    synced_hit_rect.unwrap_or_else(|| PhysicalRect::new(0, 0, 0, 0))
                };
                let pad = monitor.logical_to_physical(GHOST_PROXIMITY_PAD_LOGICAL_PX * ui_scale);
                let proximity_base = if current_stage == NotchAvoidStage::GhostRetracted {
                    anchor_rect
                } else {
                    hit_rect
                };
                let proximity_rect = proximity_base.inflate(pad, pad);
                let drop_hit_w = notch_hit_width(
                    BLACKHOLE_DROP_SIZE.0 * ui_scale,
                    BLACKHOLE_DROP_SIZE.1 * ui_scale,
                    ui_scale,
                )
                .max(anchor_size.0);
                let drop_phys_w = monitor.logical_to_physical(drop_hit_w);
                let drop_phys_h = monitor.logical_to_physical(BLACKHOLE_DROP_SIZE.1 * ui_scale);
                let top_hotzone = centered_top_drag_hotzone(monitor.physical_bounds, drop_phys_w);
                let drop_zone_rect = current_win_rect
                    .map(|w| w.centered_top_subrect(drop_phys_w, drop_phys_h))
                    .unwrap_or_else(|| {
                        monitor.top_center_rect(drop_hit_w, BLACKHOLE_DROP_SIZE.1 * ui_scale)
                    })
                    .inflate(pad, pad);
                let zones = (hit_rect, proximity_rect, top_hotzone, drop_zone_rect);
                cached_zone_key = Some(zone_key);
                cached_zones = Some(zones);
                zones
            };

            let input =
                AvoidInput::new(mode, pointer.cursor, hit_rect, proximity_rect, top_hotzone)
                    .with_drop_zone_rect(drop_zone_rect)
                    .with_ole_drag_active(ole_drag_active && drop_hub_enabled)
                    .with_internal_drag_out(
                        win_platform::is_internal_drag_out_active() || !drop_hub_enabled,
                    )
                    .with_alt_pressed(pointer.alt_pressed)
                    .with_left_button_down(pointer.left_button_down)
                    .with_fullscreen_active(fullscreen)
                    .with_foreground_maximized(maximized)
                    .with_notch_hidden(notch_hidden);

            let decision = machine.evaluate(input, now);
            apply_decision(&controller, hwnd, &input, decision, last_decision, cx);
            last_decision = Some(decision);

            let active_band_px = monitor.logical_to_physical(ACTIVE_TOP_BAND_LOGICAL_PX * ui_scale);
            let near_top =
                pointer.cursor.y <= monitor.physical_bounds.y.saturating_add(active_band_px);
            let stay_fast = near_top
                || pointer.left_button_down
                || ole_drag_active
                || matches!(
                    decision.stage(),
                    NotchAvoidStage::HoverExpanded
                        | NotchAvoidStage::GhostRetracted
                        | NotchAvoidStage::DragWake
                );
            let hidden_backoff = (notch_hidden
                || decision.stage() == NotchAvoidStage::FullscreenHidden)
                && !stay_fast;
            next_sleep = if stay_fast {
                AVOID_ACTIVE_INTERVAL
            } else if hidden_backoff {
                AVOID_HIDDEN_INTERVAL
            } else {
                AVOID_IDLE_INTERVAL
            };
        }
    })
    .detach();
}

fn apply_decision(
    controller: &WindowsController,
    hwnd: win_platform::PlatformWindowHandle,
    #[cfg_attr(not(debug_assertions), allow(unused_variables))] input: &AvoidInput,
    decision: AvoidDecision,
    previous: Option<AvoidDecision>,
    cx: &mut AsyncApp,
) {
    let visibility_changed =
        previous.is_none_or(|prev| prev.is_window_visible() != decision.is_window_visible());
    if visibility_changed
        && let Err(err) = win_platform::set_window_visible(hwnd, decision.is_window_visible())
    {
        tracing::debug!(?err, "failed to update notch_win visibility");
    }

    let click_changed =
        previous.is_none_or(|prev| prev.is_click_through() != decision.is_click_through());
    if click_changed {
        if let Err(err) = controller.set_click_through(hwnd, decision.is_click_through()) {
            tracing::warn!(?err, "failed to update notch_win click-through");
        } else {
            #[cfg(debug_assertions)]
            {
                let ex_style = win_platform::window_ex_style(hwnd).unwrap_or(0);
                let avoiding = input.notch_hidden
                    || matches!(
                        decision.stage(),
                        NotchAvoidStage::GhostRetracted | NotchAvoidStage::FullscreenHidden
                    );
                tracing::debug!(
                    click_through = decision.is_click_through(),
                    ex_style = format_args!("0x{ex_style:08X}"),
                    cursor_x = input.cursor.x,
                    cursor_y = input.cursor.y,
                    hit_x = input.hit_rect.x,
                    hit_y = input.hit_rect.y,
                    hit_w = input.hit_rect.width,
                    hit_h = input.hit_rect.height,
                    avoiding,
                    stage = ?decision.stage(),
                    "[notch-hit] click_through state changed"
                );
            }
        }
    }

    let stage_changed = previous.is_none_or(|prev| prev.stage() != decision.stage());
    if stage_changed {
        cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.update_avoid_stage(decision.stage());
            });
        });
    }
}
