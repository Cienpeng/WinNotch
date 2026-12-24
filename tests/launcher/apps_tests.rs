use super::*;

#[test]
fn builds_initials_and_aliases_and_ranks_prefix_matches() {
    let entries = vec![
        AppEntry {
            id: "app:vscode".to_owned(),
            name: "Visual Studio Code".to_owned(),
            path: PathBuf::from(r"C:\Apps\Code.lnk"),
            search_key: build_search_key("Visual Studio Code"),
            source_dir: "VS Code".to_owned(),
        },
        AppEntry {
            id: "app:wechat".to_owned(),
            name: "微信".to_owned(),
            path: PathBuf::from(r"C:\Apps\WeChat.lnk"),
            search_key: build_search_key("微信"),
            source_dir: "Tencent".to_owned(),
        },
    ];

    let vsc = match_apps(&entries, "vsc", 5);
    assert_eq!(
        vsc.first().map(|r| r.title.as_str()),
        Some("Visual Studio Code")
    );

    let wx = match_apps(&entries, "wechat", 5);
    assert_eq!(wx.first().map(|r| r.title.as_str()), Some("微信"));
}
