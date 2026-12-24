use std::path::PathBuf;

use agent_status::{AgentHookInfo, AgentKind, HookActionReport};
use gpui_kit::{AsyncApp, Context};

use super::SettingsWindow;
use super::agent_card::AgentHookCallbacks;

impl SettingsWindow {
    /// Refreshes live Hook status snapshots for all supported agents off the UI thread.
    pub(super) fn refresh_agent_hooks(&mut self, cx: &mut Context<Self>) {
        let port = self.config.agent().port();
        self._agent_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            let hooks = cx
                .background_executor()
                .spawn(async move {
                    let exe = std::env::current_exe().unwrap_or_default();
                    agent_status::inspect_all_hooks(&exe, port)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.set_agent_hooks(hooks);
                cx.notify();
            });
        }));
    }

    pub(super) fn agent_hook_callbacks(&self, cx: &Context<Self>) -> AgentHookCallbacks {
        let h_refresh = cx.entity();
        let h_all_in = cx.entity();
        let h_all_rm = cx.entity();
        let h_one_in = cx.entity();
        let h_one_rm = cx.entity();
        AgentHookCallbacks {
            on_refresh: Box::new(move |app_cx| {
                h_refresh.update(app_cx, |view, cx| view.refresh_agent_hooks(cx));
            }),
            on_install_all: Box::new(move |app_cx| {
                h_all_in.update(app_cx, |view, cx| {
                    view.run_agent_hook_op(cx, |exe, port| {
                        summarize_install_all(agent_status::install_all_hooks(&exe, port))
                    });
                });
            }),
            on_remove_all: Box::new(move |app_cx| {
                h_all_rm.update(app_cx, |view, cx| {
                    view.run_agent_hook_op(cx, |_exe, _port| {
                        summarize_remove_all(agent_status::remove_all_hooks())
                    });
                });
            }),
            on_install_one: Box::new(move |agent, app_cx| {
                h_one_in.update(app_cx, |view, cx| {
                    view.run_agent_hook_op(cx, move |exe, port| {
                        match agent_status::install_hook(agent, &exe, port) {
                            Ok(()) => (
                                false,
                                format!("{} 已安全写入，未影响原有配置", agent.display_name()),
                            ),
                            Err(err) => (true, format!("{} 写入失败：{err}", agent.display_name())),
                        }
                    });
                });
            }),
            on_remove_one: Box::new(move |agent, app_cx| {
                h_one_rm.update(app_cx, |view, cx| {
                    view.run_agent_hook_op(cx, move |_exe, _port| match agent_status::remove_hook(
                        agent,
                    ) {
                        Ok(()) => (
                            false,
                            format!("{} 已安全清除 WinNotch Hook", agent.display_name()),
                        ),
                        Err(err) => (true, format!("{} 清除失败：{err}", agent.display_name())),
                    });
                });
            }),
        }
    }

    fn run_agent_hook_op<F>(&mut self, cx: &mut Context<Self>, op: F)
    where
        F: FnOnce(PathBuf, u16) -> (bool, String) + Send + 'static,
    {
        if self.agent_busy {
            return;
        }
        let port = self.config.agent().port();
        self.agent_busy = true;
        cx.notify();
        self._agent_task = Some(cx.spawn(async move |this, cx: &mut AsyncApp| {
            let ((is_error, msg), hooks) = cx
                .background_executor()
                .spawn(async move {
                    let exe = std::env::current_exe().unwrap_or_default();
                    let result = op(exe.clone(), port);
                    let hooks = agent_status::inspect_all_hooks(&exe, port);
                    (result, hooks)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.finish_agent_hook_op(hooks, is_error, msg, cx);
            });
        }));
    }

    fn set_agent_hooks(&mut self, hooks: Vec<AgentHookInfo>) {
        self.agent_hooks = hooks;
    }

    fn finish_agent_hook_op(
        &mut self,
        hooks: Vec<AgentHookInfo>,
        is_error: bool,
        msg: String,
        cx: &mut Context<Self>,
    ) {
        self.agent_busy = false;
        self.agent_hooks = hooks;
        self.show_toast(is_error, msg, cx);
    }
}

fn summarize_install_all(reports: Vec<HookActionReport>) -> (bool, String) {
    let skipped = AgentKind::ALL.len().saturating_sub(reports.len());
    let mut ok_count = 0usize;
    let mut errs = Vec::new();
    for report in reports {
        let name = report.agent().display_name();
        match report.outcome() {
            Ok(()) => ok_count += 1,
            Err(err) => errs.push(format!("{name}：{err}")),
        }
    }
    if errs.is_empty() {
        if ok_count == 0 {
            (
                false,
                format!("未检测到可写入的 Agent 目录（跳过 {skipped} 项未安装工具）"),
            )
        } else if skipped > 0 {
            (
                false,
                format!("已写入 {ok_count} 项，跳过 {skipped} 项未安装工具"),
            )
        } else {
            (false, format!("已写入全部 {ok_count} 项，未影响原有配置"))
        }
    } else if ok_count > 0 {
        (
            true,
            format!(
                "已写入 {ok_count} 项（跳过 {skipped} 项），部分失败：{}",
                errs.join("；")
            ),
        )
    } else {
        (true, errs.join("；"))
    }
}

fn summarize_remove_all(reports: Vec<HookActionReport>) -> (bool, String) {
    if reports.is_empty() {
        return (false, "未检测到已接入的 WinNotch 配置".to_owned());
    }
    let mut ok_names = Vec::new();
    let mut errs = Vec::new();
    for report in reports {
        let name = report.agent().display_name();
        match report.outcome() {
            Ok(()) => ok_names.push(name),
            Err(err) => errs.push(format!("{name}：{err}")),
        }
    }
    if errs.is_empty() {
        (
            false,
            format!("已安全清除 {} 项：{}", ok_names.len(), ok_names.join("、")),
        )
    } else {
        (true, errs.join("；"))
    }
}
