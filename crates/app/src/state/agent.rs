use std::time::Instant;

use agent_status::{ActiveAgentView, AgentEvent, AgentServer, AgentStatusManager};
use core_state::{AgentStatusConfig, EventBus, StateEvent};
use gpui_kit::Task;
use tokio::sync::{mpsc, watch};

/// Bundles the loopback HTTP server, multi-session arbiter, and watch broadcaster inside `AppRuntime`.
pub(crate) struct AgentRuntime {
    server: Option<AgentServer>,
    manager: AgentStatusManager,
    event_tx: mpsc::UnboundedSender<AgentEvent>,
    watch_tx: watch::Sender<Option<ActiveAgentView>>,
    expiry_task: Option<Task<()>>,
}

impl AgentRuntime {
    /// Initializes `AgentRuntime` and returns the event receiver for `agent_loop`.
    pub(crate) fn new(
        enabled: bool,
        cfg: &AgentStatusConfig,
        event_bus: &EventBus,
    ) -> (Self, mpsc::UnboundedReceiver<AgentEvent>) {
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let (watch_tx, _) = watch::channel(None);
        let mut runtime = Self {
            server: None,
            manager: AgentStatusManager::new(cfg.done_display_secs(), cfg.stale_working_secs()),
            event_tx,
            watch_tx,
            expiry_task: None,
        };
        if enabled {
            runtime.start_server(cfg.port(), event_bus);
        }
        (runtime, event_rx)
    }

    /// Subscribes to winning active-agent snapshots for `NotchView` and `PetNotchState`.
    pub(crate) fn subscribe(&self) -> watch::Receiver<Option<ActiveAgentView>> {
        self.watch_tx.subscribe()
    }

    /// Starts or genuinely stops the loopback listener thread and updates decay timers.
    pub(crate) fn sync_server(
        &mut self,
        enabled: bool,
        cfg: &AgentStatusConfig,
        event_bus: &EventBus,
    ) -> Option<Instant> {
        self.manager
            .update_timeouts(cfg.done_display_secs(), cfg.stale_working_secs());
        if !enabled {
            self.stop_server();
            self.manager.clear();
            self.expiry_task = None;
            self.publish_if_changed(None);
            return None;
        }
        let needs_restart = self
            .server
            .as_ref()
            .is_none_or(|srv| srv.port() != cfg.port());
        if needs_restart {
            self.stop_server();
            self.start_server(cfg.port(), event_bus);
        }
        self.manager.next_expiry()
    }

    /// Applies an incoming [`AgentEvent`], broadcasts changes, and returns the next expiry deadline.
    pub(crate) fn apply_event(&mut self, event: AgentEvent) -> Option<Instant> {
        let now = Instant::now();
        let active = self.manager.apply_event(event, now);
        self.publish_if_changed(active);
        self.manager.next_expiry()
    }

    /// Dismisses the currently displayed active session (click-to-read from the notch).
    pub(crate) fn dismiss_active(&mut self) -> Option<Instant> {
        let now = Instant::now();
        let active = self.manager.dismiss_active(now);
        self.publish_if_changed(active);
        self.manager.next_expiry()
    }

    /// Purges expired `Done` / stale `Working` sessions and returns the next expiry deadline.
    pub(crate) fn prune_expired(&mut self) -> Option<Instant> {
        let now = Instant::now();
        if self.manager.prune_expired(now) {
            let active = self.manager.active_view(now);
            self.publish_if_changed(active);
        }
        self.manager.next_expiry()
    }

    /// Stores the active one-shot expiry timer task (cancels any previous timer automatically).
    pub(crate) fn set_expiry_task(&mut self, task: Option<Task<()>>) {
        self.expiry_task = task;
    }

    /// Stops the listener thread, releases the TCP port, and cancels any pending expiry timer.
    pub(crate) fn shutdown(&mut self) {
        self.stop_server();
        self.expiry_task = None;
        self.manager.clear();
        self.publish_if_changed(None);
    }

    fn start_server(&mut self, port: u16, event_bus: &EventBus) {
        let tx = self.event_tx.clone();
        match AgentServer::start(port, move |event| {
            let _ = tx.send(event);
        }) {
            Ok(server) => self.server = Some(server),
            Err(err) => {
                tracing::warn!(?err, port, "[agent-status] failed to bind loopback server");
                event_bus.publish_event(StateEvent::SettingsToast {
                    is_error: true,
                    message: format!("Agent 监听启动失败：{err}"),
                });
            }
        }
    }

    fn stop_server(&mut self) {
        if let Some(mut server) = self.server.take() {
            server.stop();
        }
    }

    fn publish_if_changed(&self, next: Option<ActiveAgentView>) {
        if *self.watch_tx.borrow() != next {
            let _ = self.watch_tx.send(next);
        }
    }
}
