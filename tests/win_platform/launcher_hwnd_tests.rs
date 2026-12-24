use super::*;

#[test]
fn launcher_style_strips_chrome_and_sets_popup() {
    let dirty = STYLE_CAPTION | STYLE_THICKFRAME | STYLE_BORDER | STYLE_DLGFRAME | STYLE_SYSMENU;
    let clean = compute_launcher_style(dirty);
    assert_eq!(clean & STYLE_CAPTION, 0);
    assert_eq!(clean & STYLE_THICKFRAME, 0);
    assert_eq!(clean & STYLE_BORDER, 0);
    assert_eq!(clean & STYLE_DLGFRAME, 0);
    assert_eq!(clean & STYLE_SYSMENU, 0);
    assert_ne!(clean & STYLE_POPUP, 0);
}

#[test]
fn launcher_ex_style_clears_click_through_edges_and_no_activate_flags() {
    let dirty = EX_STYLE_APPWINDOW
        | EX_STYLE_NOACTIVATE
        | EX_STYLE_TRANSPARENT
        | EX_STYLE_LAYERED
        | EX_STYLE_WINDOWEDGE
        | EX_STYLE_CLIENTEDGE
        | EX_STYLE_STATICEDGE
        | EX_STYLE_DLGMODALFRAME
        | 0x0020_0000;
    let clean = compute_launcher_ex_style(dirty);
    assert_eq!(clean & EX_STYLE_APPWINDOW, 0);
    assert_eq!(clean & EX_STYLE_NOACTIVATE, 0);
    assert_eq!(clean & EX_STYLE_TRANSPARENT, 0);
    assert_eq!(clean & EX_STYLE_LAYERED, 0);
    assert_eq!(clean & EX_STYLE_WINDOWEDGE, 0);
    assert_eq!(clean & EX_STYLE_CLIENTEDGE, 0);
    assert_eq!(clean & EX_STYLE_STATICEDGE, 0);
    assert_eq!(clean & EX_STYLE_DLGMODALFRAME, 0);
    assert_ne!(clean & EX_STYLE_TOPMOST, 0);
    assert_ne!(clean & EX_STYLE_TOOLWINDOW, 0);
    // Preserves DirectComposition WS_EX_NOREDIRECTIONBITMAP bit.
    assert_ne!(clean & 0x0020_0000, 0);
}
