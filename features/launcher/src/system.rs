#[cfg(test)]
use nucleo_matcher::Config;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Matcher, Utf32Str};

use crate::model::{ActionKind, ResultKind, ResultMeta, SearchResult, SystemCommand};

struct SystemCommandSpec {
    cmd: SystemCommand,
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    keywords: &'static str,
}

const SYSTEM_COMMANDS: &[SystemCommandSpec] = &[
    SystemCommandSpec {
        cmd: SystemCommand::LockScreen,
        id: "sys:lock",
        title: "锁屏",
        subtitle: "锁定当前 Windows 会话",
        keywords: "锁屏 锁定 lock screen suoping",
    },
    SystemCommandSpec {
        cmd: SystemCommand::Sleep,
        id: "sys:sleep",
        title: "睡眠",
        subtitle: "使计算机进入低功耗睡眠状态",
        keywords: "睡眠 休眠 sleep suspend shuimian",
    },
    SystemCommandSpec {
        cmd: SystemCommand::OpenSettings,
        id: "sys:settings",
        title: "打开 Windows 设置",
        subtitle: "系统设置 (ms-settings:)",
        keywords: "设置 系统设置 windows settings shezhi",
    },
    SystemCommandSpec {
        cmd: SystemCommand::OpenTaskManager,
        id: "sys:taskmgr",
        title: "打开任务管理器",
        subtitle: "查看进程与性能 (taskmgr.exe)",
        keywords: "任务管理器 进程 task manager taskmgr renwuguanliqi",
    },
    SystemCommandSpec {
        cmd: SystemCommand::OpenTerminal,
        id: "sys:terminal",
        title: "打开终端",
        subtitle: "Windows Terminal / cmd",
        keywords: "终端 命令行 terminal wt cmd powershell zhongduan",
    },
    SystemCommandSpec {
        cmd: SystemCommand::EmptyRecycleBin,
        id: "sys:recycle",
        title: "清空回收站",
        subtitle: "永久删除回收站中的文件",
        keywords: "清空回收站 回收站 垃圾箱 empty recycle bin huishouzhan",
    },
    SystemCommandSpec {
        cmd: SystemCommand::RefreshAppIndex,
        id: "sys:refresh-apps",
        title: "刷新应用索引",
        subtitle: "重新扫描开始菜单应用程序",
        keywords: "刷新应用索引 重建索引 refresh reload apps reindex shuaxin",
    },
    SystemCommandSpec {
        cmd: SystemCommand::UnpinAllWindows,
        id: "sys:unpin-all",
        title: "取消所有窗口置顶",
        subtitle: "释放全部已置顶窗口并隐藏高亮边框",
        keywords: "取消所有窗口置顶 取消置顶 窗口置顶 置顶 unpin pin always on top quxiaozhiding",
    },
    SystemCommandSpec {
        cmd: SystemCommand::OpenWinNotchSettings,
        id: "sys:winnotch-settings",
        title: "WinNotch 设置",
        subtitle: "打开 WinNotch 独立设置中心",
        keywords: "winnotch 设置 偏好 配置 settings preferences shezhi pianhao",
    },
];

/// Fuzzy-matches built-in system commands against Chinese, English, and Pinyin keywords.
#[cfg(test)]
pub fn match_system_commands(query: &str, limit: usize) -> Vec<SearchResult> {
    let mut matcher = Matcher::new(Config::DEFAULT);
    match_system_commands_with_matcher(query, limit, &mut matcher)
}

/// Fuzzy-matches built-in system commands reusing an existing `nucleo_matcher::Matcher`.
pub fn match_system_commands_with_matcher(
    query: &str,
    limit: usize,
    matcher: &mut Matcher,
) -> Vec<SearchResult> {
    if limit == 0 {
        return Vec::new();
    }
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return SYSTEM_COMMANDS
            .iter()
            .take(limit)
            .map(|spec| spec_to_result(spec, 0))
            .collect();
    }

    let query_lower = trimmed.to_lowercase();
    let pattern = Pattern::parse(trimmed, CaseMatching::Ignore, Normalization::Smart);
    let mut buf = Vec::new();
    let mut scored: Vec<(&SystemCommandSpec, u32)> = Vec::new();

    for spec in SYSTEM_COMMANDS {
        buf.clear();
        let haystack = Utf32Str::new(spec.keywords, &mut buf);
        let Some(base_score) = pattern.score(haystack, matcher) else {
            continue;
        };
        let title_lower = spec.title.to_lowercase();
        let boost = if title_lower == query_lower {
            250
        } else if title_lower.contains(&query_lower) {
            100
        } else {
            0
        };
        scored.push((spec, base_score.saturating_add(boost)));
    }

    scored.sort_by_key(|a| std::cmp::Reverse(a.1));
    scored
        .into_iter()
        .take(limit)
        .map(|(spec, score)| spec_to_result(spec, score))
        .collect()
}

fn spec_to_result(spec: &SystemCommandSpec, score: u32) -> SearchResult {
    SearchResult {
        id: spec.id.to_owned(),
        kind: ResultKind::System,
        action: ActionKind::RunSystem(spec.cmd),
        title: spec.title.to_owned(),
        subtitle: spec.subtitle.to_owned(),
        path: None,
        score,
        meta: ResultMeta {
            system_cmd: Some(spec.cmd),
            ..Default::default()
        },
    }
}

#[cfg(test)]
#[path = "../../../tests/launcher/system_tests.rs"]
mod tests;
