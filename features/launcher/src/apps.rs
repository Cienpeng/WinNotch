use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[cfg(test)]
use nucleo_matcher::Config;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Matcher, Utf32Str};

use crate::model::{ActionKind, AppEntry, ResultKind, ResultMeta, SearchResult};

const MAX_SCAN_DEPTH: usize = 6;

const BUILTIN_ALIASES: &[(&str, &str)] = &[
    ("微信", "wechat weixin wx"),
    ("企业微信", "wecom qiyeweixin qywx"),
    ("网易云音乐", "netease wangyiyun music wyy"),
    ("qq音乐", "qqmusic yinyue"),
    ("腾讯会议", "tencent meeting huiyi"),
    ("飞书", "feishu lark"),
    ("钉钉", "dingtalk dingding"),
    ("记事本", "notepad jishiben"),
    ("计算器", "calculator calc jisuanqi"),
    ("画图", "paint huatu mspaint"),
    ("设置", "settings shezhi"),
    ("终端", "terminal wt powershell cmd zhongduan"),
    ("命令提示符", "cmd command prompt"),
    ("任务管理器", "taskmgr task manager renwu"),
    ("文件资源管理器", "explorer files ziyuan"),
    ("控制面板", "control panel kongzhi"),
    ("微软浏览器", "edge browser liulanqi"),
    ("谷歌浏览器", "chrome google browser"),
    ("火狐", "firefox browser"),
    ("百度网盘", "baidupan netdisk wangpan"),
    ("阿里云盘", "alipan cloud"),
    ("剪映", "jianying capcut"),
    ("哔哩哔哩", "bilibili bili"),
    ("迅雷", "xunlei thunder"),
    ("向日葵", "sunlogin xiangrikui"),
];

/// Scans Windows Start Menu `Programs` directories for `.lnk` and `.exe` entries.
pub fn scan_start_menu_apps() -> Vec<AppEntry> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(program_data) = std::env::var("ProgramData") {
        dirs.push(PathBuf::from(program_data).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(app_data) = std::env::var("APPDATA") {
        dirs.push(PathBuf::from(app_data).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    scan_app_dirs(&dirs)
}

/// Scans the given root directories recursively for `.lnk` and `.exe` files, deduplicating by name.
pub fn scan_app_dirs(roots: &[PathBuf]) -> Vec<AppEntry> {
    let mut by_name: HashMap<String, (bool, AppEntry)> = HashMap::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let source_dir = root.to_string_lossy().into_owned();
        walk_dir(root, root, &source_dir, 0, &mut by_name);
    }

    let mut entries: Vec<AppEntry> = by_name.into_values().map(|(_, entry)| entry).collect();
    // `search_key` always begins with the lowercased app name.
    entries.sort_by(|a, b| a.search_key.cmp(&b.search_key));
    entries
}

fn walk_dir(
    root: &Path,
    dir: &Path,
    source_dir: &str,
    depth: usize,
    out: &mut HashMap<String, (bool, AppEntry)>,
) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            walk_dir(root, &path, source_dir, depth + 1, out);
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let is_lnk = ext.eq_ignore_ascii_case("lnk");
        let is_exe = ext.eq_ignore_ascii_case("exe");
        if !is_lnk && !is_exe {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let name = stem.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("desktop") {
            continue;
        }
        let norm_name = name.to_lowercase();
        // Skip duplicate names unless a `.lnk` replaces a previously seen `.exe`.
        if let Some((existing_is_lnk, _)) = out.get(&norm_name)
            && (*existing_is_lnk || !is_lnk)
        {
            continue;
        }

        let subtitle = dir
            .strip_prefix(root)
            .ok()
            .filter(|rel| !rel.as_os_str().is_empty())
            .map(|rel| rel.to_string_lossy().into_owned())
            .unwrap_or_else(|| source_dir.to_owned());

        let search_key = build_search_key(name);
        let entry = AppEntry {
            id: format!("app:{norm_name}"),
            name: name.to_owned(),
            path,
            search_key,
            source_dir: subtitle,
        };
        out.insert(norm_name, (is_lnk, entry));
    }
}

/// Builds a normalized fuzzy-matching key combining lowercase name, ASCII initials, and aliases.
pub(crate) fn build_search_key(name: &str) -> String {
    let lower = name.to_lowercase();
    let mut parts = vec![lower.clone()];

    let initials: String = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|word| word.chars().next().filter(|c| c.is_ascii_alphanumeric()))
        .collect();
    if initials.len() >= 2 {
        parts.push(initials);
    }

    for (needle, alias) in BUILTIN_ALIASES {
        if lower.contains(needle) {
            parts.push((*alias).to_owned());
        }
    }

    parts.join(" ")
}

/// Fuzzy-matches cached [`AppEntry`] items using `nucleo-matcher`.
#[cfg(test)]
pub fn match_apps(entries: &[AppEntry], query: &str, limit: usize) -> Vec<SearchResult> {
    let mut matcher = Matcher::new(Config::DEFAULT);
    match_apps_with_matcher(entries, query, limit, &mut matcher)
}

/// Fuzzy-matches cached [`AppEntry`] items reusing a caller-owned [`Matcher`] scratch buffer.
pub(crate) fn match_apps_with_matcher(
    entries: &[AppEntry],
    query: &str,
    limit: usize,
    matcher: &mut Matcher,
) -> Vec<SearchResult> {
    if limit == 0 || entries.is_empty() {
        return Vec::new();
    }
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return entries
            .iter()
            .take(limit)
            .map(|entry| app_to_result(entry, 0))
            .collect();
    }

    let query_lower = trimmed.to_lowercase();
    let pattern = Pattern::parse(trimmed, CaseMatching::Ignore, Normalization::Smart);
    let mut buf = Vec::new();
    let mut scored: Vec<(&AppEntry, u32)> = Vec::new();

    for entry in entries {
        buf.clear();
        let haystack = Utf32Str::new(&entry.search_key, &mut buf);
        let Some(base_score) = pattern.score(haystack, matcher) else {
            continue;
        };
        let name_lower_len = entry.name.len().min(entry.search_key.len());
        let name_prefix = entry
            .search_key
            .get(..name_lower_len)
            .unwrap_or(&entry.search_key);
        let boost = if name_prefix == query_lower {
            250
        } else if name_prefix.starts_with(&query_lower) {
            120
        } else if name_prefix.contains(&query_lower) {
            50
        } else {
            0
        };
        scored.push((entry, base_score.saturating_add(boost)));
    }

    scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.name.cmp(&b.0.name)));
    scored
        .into_iter()
        .take(limit)
        .map(|(entry, score)| app_to_result(entry, score))
        .collect()
}

fn app_to_result(entry: &AppEntry, score: u32) -> SearchResult {
    SearchResult {
        id: entry.id.clone(),
        kind: ResultKind::App,
        action: ActionKind::LaunchApp(entry.path.clone()),
        title: entry.name.clone(),
        subtitle: entry.source_dir.clone(),
        path: Some(entry.path.clone()),
        score,
        meta: ResultMeta::default(),
    }
}

#[cfg(test)]
#[path = "../../../tests/launcher/apps_tests.rs"]
mod tests;
