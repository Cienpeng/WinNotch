use std::time::{Duration, Instant};

use agent_status::AgentEvent;
use gpui_kit::{App, AsyncApp, BorrowAppContext as _};
use tokio::sync::mpsc;

use crate::state::AppRuntime;

/// Spawns the foreground loop forwarding loopback `AgentEvent`s into `AppRuntime`.
pub(crate) fn spawn_agent_loop(mut rx: mpsc::UnboundedReceiver<AgentEvent>, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(event) = rx.recv().await {
            let (quitting, next_expiry) = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    if runtime.is_quitting() {
                        return (true, None);
                    }
                    (false, runtime.apply_agent_event(event))
                })
            });
            if quitting {
                break;
            }
            reschedule_expiry(next_expiry, cx);
        }
    })
    .detach();
}

/// Schedules a single on-demand background timer for the earliest `Done` / stale `Working` expiry.
pub(crate) fn reschedule_expiry(next_expiry: Option<Instant>, cx: &mut AsyncApp) {
    let Some(mut deadline) = next_expiry else {
        cx.update(|app_cx| {
            app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                runtime.set_agent_expiry_task(None);
            });
        });
        return;
    };

    let task = cx.spawn(async move |cx: &mut AsyncApp| {
        loop {
            let delay = deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(50));
            cx.background_executor().timer(delay).await;
            let (quitting, follow_up) = cx.update(|app_cx| {
                app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                    if runtime.is_quitting() {
                        return (true, None);
                    }
                    (false, runtime.prune_expired_agents())
                })
            });
            if quitting {
                break;
            }
            match follow_up {
                Some(next) => deadline = next,
                None => {
                    cx.update(|app_cx| {
                        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
                            runtime.set_agent_expiry_task(None);
                        });
                    });
                    break;
                }
            }
        }
    });

    cx.update(|app_cx| {
        app_cx.update_global::<AppRuntime, _>(|runtime, _| {
            runtime.set_agent_expiry_task(Some(task));
        });
    });
}
