use super::*;

#[test]
fn matches_chinese_and_english_system_keywords() {
    let lock = match_system_commands("lock", 5);
    assert_eq!(lock.first().map(|r| r.title.as_str()), Some("锁屏"));

    let term = match_system_commands("终端", 5);
    assert_eq!(term.first().map(|r| r.title.as_str()), Some("打开终端"));

    let refresh = match_system_commands("reindex", 5);
    assert_eq!(
        refresh.first().map(|r| r.title.as_str()),
        Some("刷新应用索引")
    );

    let unpin_en = match_system_commands("unpin", 5);
    assert_eq!(
        unpin_en.first().map(|r| r.title.as_str()),
        Some("取消所有窗口置顶")
    );

    let unpin_zh = match_system_commands("取消置顶", 5);
    assert_eq!(
        unpin_zh.first().map(|r| r.title.as_str()),
        Some("取消所有窗口置顶")
    );

    let prefs = match_system_commands("偏好", 5);
    assert_eq!(
        prefs.first().map(|r| r.title.as_str()),
        Some("WinNotch 设置")
    );
    let wn_settings = match_system_commands("winnotch", 5);
    assert_eq!(
        wn_settings.first().map(|r| r.title.as_str()),
        Some("WinNotch 设置")
    );
}
