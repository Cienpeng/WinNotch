mod app_icon;
mod autostart;
mod avoid_machine;
mod backdrop;
mod clipboard_io;
mod clipboard_read;
mod clipboard_watcher;
mod controller;
mod dib_png;
mod drag_out;
mod drop_target;
mod error;
mod everything_ipc;
mod everything_proto;
mod file_actions;
mod file_lock;
mod floating_window;
mod foreground;
mod gpu_telemetry;
mod hit_test;
mod hotkey;
mod hotkey_keys;
mod hwnd;
mod internal;
mod launcher_actions;
mod launcher_hwnd;
mod monitor;
mod pin_window;
mod telemetry;
mod window_icon;

pub use app_icon::extract_app_icon_png;
pub use autostart::{format_autostart_command, is_autostart_enabled, set_autostart};
pub use avoid_machine::{
    AvoidDecision, AvoidInput, AvoidStateMachine, DRAG_WAKE_HOTZONE_LOGICAL_PX,
    GHOST_PROXIMITY_PAD_LOGICAL_PX, HOVER_EXPAND_DELAY,
};
pub use backdrop::{SidebarBackdrop, apply_sidebar_backdrop};
pub use clipboard_io::*;
pub use clipboard_read::read_clipboard_image_png;
pub use clipboard_watcher::*;
pub use controller::*;
pub use dib_png::convert_dib_to_png;
pub use drag_out::{DragOutOutcome, is_internal_drag_out_active, start_file_drag};
pub use drop_target::{DropTargetEvent, DropTargetGuard, DropTargetReceiver, register_drop_target};
pub use error::WinPlatformError;
pub use everything_ipc::{EverythingClient, is_everything_running};
pub use everything_proto::{EverythingHit, EverythingStatus};
pub use file_actions::{copy_files_to_clipboard, reveal_in_explorer};
pub use file_lock::{LockingProcess, TerminateError, find_locking_processes, terminate_process};
pub use floating_window::*;
pub use foreground::{
    ForegroundState, is_foreground_maximized, is_fullscreen_app_active, query_foreground_state,
};
pub use hit_test::*;
pub use hotkey::*;
pub use hwnd::*;
pub use launcher_actions::{PlatformSystemAction, launch_path, open_folder, run_system_command};
pub use launcher_hwnd::{configure_launcher_window, reapply_launcher_dwm_no_shadow};
pub use monitor::*;
pub use pin_window::*;
pub use telemetry::*;
pub use window_icon::*;
