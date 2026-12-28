use std::path::PathBuf;

pub use tokio::sync::broadcast::error::RecvError as EventRecvError;
use tokio::sync::{broadcast, mpsc};

/// Receiver half for application commands routed to the runtime loop.
pub type CommandReceiver = mpsc::UnboundedReceiver<AppCommand>;

/// Receiver half for state change notifications broadcast by `EventBus`.
pub type EventReceiver = broadcast::Receiver<StateEvent>;

use crate::{
    AppConfig, AvoidMode, CoreStateError, FeatureId, HoverAction, IdleMode, NotchAvoidStage,
    NotchState, ShortcutsConfig, SidebarTab, UiScale,
};

const EVENT_CHANNEL_CAPACITY: usize = 128;

/// File drag-and-drop lifecycle events forwarded from Win32 OLE `IDropTarget`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropTargetEvent {
    DragEnter,
    DragOver,
    DragLeave,
    Dropped(Vec<PathBuf>),
}

/// Feedback tone for brief pin-window status notifications rendered in `notch_win`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinFeedbackKind {
    Pinned,
    Unpinned,
    AccessDenied,
    Error,
}

/// Commands dispatched from UI controls or the system tray to the app runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppCommand {
    SetAvoidMode(AvoidMode),
    SetIdleMode(IdleMode),
    SetUiScale(UiScale),
    SetDarkMode(bool),
    SetIgnoreBrowserSessions(bool),
    SetAutoStart(bool),
    ShowTrayMenu {
        x: i32,
        y: i32,
        from_left_click: bool,
    },
    HideTrayMenu,
    SyncAutoStartResult {
        enabled: bool,
        error: Option<String>,
    },
    SetFeatureEnabled {
        feature: FeatureId,
        enabled: bool,
    },
    SetPetSkin(String),
    SetPetShowInMusic(bool),
    SetClipboardMaxItems(usize),
    SetClipboardImageCacheMb(u64),
    SetHoverActionEnabled {
        action: HoverAction,
        enabled: bool,
    },
    ResetConfigDefaults,
    OpenSettings,
    CloseSettings,
    OpenClipboardDetail(String),
    CloseClipboardDetail,
    OpenDataDir,
    ClearLyricsCache,
    ClearBlackholeHistory,
    ClearClipboardHistory,
    ClearStickyNotes,
    ClearStickerBoard,
    SetNotchState(NotchState),
    #[cfg(debug_assertions)]
    SetDebugNotchOverride(Option<NotchState>),
    SetBlackholeDragActive(bool),
    SyncBlackholeCount(usize),
    NotifyBlackholeIngested {
        ingested_count: usize,
        total_count: usize,
    },
    StartBlackholeDragOut(Vec<PathBuf>),
    NotifyClipboardChanged,
    NotifyStickyNotesChanged,
    UnpinActiveStickyNote,
    InspectFileLocks(Vec<PathBuf>),
    OpenStickerWindow(String),
    ToggleStickerWindow(String),
    CloseStickerWindow(String),
    CloseAllStickerWindows,
    ToggleLauncher,
    SetLauncherOpen(bool),
    SetLauncherExpanded(bool),
    TogglePinActiveWindow,
    UnpinAllWindows,
    NotifyPinFeedback {
        kind: PinFeedbackKind,
        message: String,
    },
    ToggleSidebar,
    ToggleSidebarTab(SidebarTab),
    SetSidebarOpen(bool),
    SuspendHotkeys,
    ResumeHotkeys,
    ApplyShortcuts {
        shortcuts: ShortcutsConfig,
        is_reset: bool,
    },
    CommitShortcuts(ShortcutsConfig),
    DismissActiveAgent,
    Quit,
}

/// Broadcast notifications emitted after `AppState` transitions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateEvent {
    ConfigChanged(AppConfig),
    AvoidStageChanged(NotchAvoidStage),
    NotchStateChanged(NotchState),
    #[cfg(debug_assertions)]
    DebugNotchOverrideChanged(Option<NotchState>),
    BlackholeDragActiveChanged(bool),
    BlackholeCountChanged(usize),
    BlackholeFilesIngested {
        ingested_count: usize,
        total_count: usize,
    },
    ClipboardHistoryChanged,
    LyricsCacheChanged,
    StickyNotesChanged,
    StickerBoardChanged,
    StickerWindowsChanged,
    ServicesChanged,
    LauncherVisibilityChanged(bool),
    PinFeedback {
        kind: PinFeedbackKind,
        message: String,
    },
    SidebarVisibilityChanged(bool),
    SettingsToast {
        is_error: bool,
        message: String,
    },
    QuitRequested,
}

/// Cross-thread command sender and state event broadcaster.
#[derive(Clone)]
pub struct EventBus {
    command_tx: mpsc::UnboundedSender<AppCommand>,
    event_tx: broadcast::Sender<StateEvent>,
}

impl EventBus {
    /// Creates a new `EventBus` paired with the runtime's command receiver.
    pub fn new() -> (Self, mpsc::UnboundedReceiver<AppCommand>) {
        let (command_tx, command_rx) = mpsc::unbounded_channel();
        let (event_tx, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        (
            Self {
                command_tx,
                event_tx,
            },
            command_rx,
        )
    }

    /// Sends a command to the application runtime loop.
    pub fn send_command(&self, command: AppCommand) -> Result<(), CoreStateError> {
        self.command_tx
            .send(command)
            .map_err(|_| CoreStateError::CommandChannelClosed)
    }

    /// Broadcasts a state change event; succeeds silently when no subscribers exist.
    pub fn publish_event(&self, event: StateEvent) {
        let _ = self.event_tx.send(event);
    }

    /// Subscribes to `StateEvent` broadcasts.
    pub fn subscribe(&self) -> broadcast::Receiver<StateEvent> {
        self.event_tx.subscribe()
    }
}

#[cfg(test)]
#[path = "../../../tests/core_state/event_tests.rs"]
mod tests;
