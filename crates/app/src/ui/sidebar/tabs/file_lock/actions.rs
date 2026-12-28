use std::path::PathBuf;

use file_lock::expand_targets;
use gpui_kit::{AsyncApp, Context, SharedString};

use super::{FileLockTabView, ScanState};

impl FileLockTabView {
    pub(in crate::ui::sidebar) fn set_targets(
        &mut self,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        self.targets = paths;
        self.truncated = false;
        self.pid_errors.clear();
        self.terminating_pids.clear();
        self.start_scan(cx);
    }

    pub(super) fn clear_targets(&mut self, cx: &mut Context<Self>) {
        self.scan_generation = self.scan_generation.wrapping_add(1);
        self._scan_task = None;
        self.targets.clear();
        self.truncated = false;
        self.scan_state = ScanState::Idle;
        self.pid_errors.clear();
        self.terminating_pids.clear();
        cx.notify();
    }

    pub(super) fn start_scan(&mut self, cx: &mut Context<Self>) {
        if self.targets.is_empty() {
            self.scan_state = ScanState::Idle;
            cx.notify();
            return;
        }
        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        let targets = self.targets.clone();
        self.scan_state = ScanState::Scanning;
        self.pid_errors.clear();
        cx.notify();

        self._scan_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let expanded = expand_targets(&targets);
                    let result = if expanded.files.is_empty() {
                        Ok(Vec::new())
                    } else {
                        win_platform::find_locking_processes(&expanded.files)
                    };
                    (expanded.truncated, result)
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                if view.scan_generation != generation {
                    return;
                }
                let (truncated, result) = outcome;
                view.truncated = truncated;
                view.scan_state = match result {
                    Ok(processes) => ScanState::Done(processes),
                    Err(err) => {
                        tracing::warn!(%err, "[file-lock-ui] Restart Manager scan failed");
                        ScanState::Error(SharedString::from(err))
                    }
                };
                cx.notify();
            });
        }));
    }

    pub(super) fn terminate_pid(&mut self, pid: u32, cx: &mut Context<Self>) {
        if !self.terminating_pids.insert(pid) {
            return;
        }
        let generation = self.scan_generation;
        self.pid_errors.remove(&pid);
        cx.notify();

        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = cx
                .background_executor()
                .spawn(async move { win_platform::terminate_process(pid) })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.scan_generation != generation {
                    return;
                }
                view.terminating_pids.remove(&pid);
                match result {
                    Ok(()) => {
                        // Automatically re-scan to confirm the file lock is released.
                        view.start_scan(cx);
                    }
                    Err(err) => {
                        tracing::warn!(?err, pid, "[file-lock-ui] failed to terminate process");
                        view.pid_errors.insert(pid, err);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}
