use super::*;

#[test]
fn format_autostart_command_quotes_spaces_and_strips_verbatim_prefix() {
    let with_spaces = Path::new(r"C:\Program Files\WinNotch\winnotch.exe");
    assert_eq!(
        format_autostart_command(with_spaces),
        "\"C:\\Program Files\\WinNotch\\winnotch.exe\""
    );

    let verbatim = Path::new(r"\\?\D:\My Apps\WinNotch\winnotch.exe");
    assert_eq!(
        format_autostart_command(verbatim),
        "\"D:\\My Apps\\WinNotch\\winnotch.exe\""
    );
}
