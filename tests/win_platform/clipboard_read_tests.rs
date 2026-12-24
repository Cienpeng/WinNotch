use super::*;

#[test]
fn friendly_process_name_maps_common_apps_cleanly() {
    assert_eq!(friendly_process_name("Code").as_deref(), Some("VS Code"));
    assert_eq!(friendly_process_name("msedge").as_deref(), Some("Edge"));
    assert_eq!(friendly_process_name("WeChat").as_deref(), Some("微信"));
    assert_eq!(
        friendly_process_name("CustomTool").as_deref(),
        Some("CustomTool")
    );
    assert_eq!(friendly_process_name("   "), None);
}
