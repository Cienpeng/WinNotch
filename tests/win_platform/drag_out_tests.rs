use super::*;

#[test]
fn clean_path_strips_verbatim_prefixes_and_null_terminates() {
    assert_eq!(
        clean_windows_path_str(Path::new(r"\\?\C:\Demo\测试.png")),
        r"C:\Demo\测试.png"
    );
    assert_eq!(
        clean_windows_path_str(Path::new(r"\\?\UNC\srv\share\a.txt")),
        r"\\srv\share\a.txt"
    );
    let wide = clean_windows_path_wide(Path::new(r"\\?\C:\a.txt"));
    assert_eq!(wide.last().copied(), Some(0));
    assert_eq!(
        String::from_utf16(&wide[..wide.len() - 1]).expect("valid utf16"),
        r"C:\a.txt"
    );
}

#[test]
fn internal_drag_out_guard_sets_and_resets_flag() {
    assert!(!is_internal_drag_out_active());
    {
        let _guard = InternalDragOutGuard::enter();
        assert!(is_internal_drag_out_active());
    }
    assert!(!is_internal_drag_out_active());
}
