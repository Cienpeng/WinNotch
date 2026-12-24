use super::*;

fn sample(hwnd: isize, title: &str, ts: u64) -> PinnedWindowInfo {
    PinnedWindowInfo::new(hwnd, title.to_owned(), "TestWnd".to_owned(), 1000, ts)
}

#[test]
fn default_border_style_matches_spec() {
    let style = BorderStyle::default();
    assert_eq!(style.color_rgb, [0x38, 0xBD, 0xF8]);
    assert!((style.thickness_px - 1.5).abs() < f32::EPSILON);
    assert!((style.corner_radius_px - 8.0).abs() < f32::EPSILON);
    assert!((style.clamped_opacity() - 0.92).abs() < f32::EPSILON);
}

#[test]
fn supports_multiple_windows_deduplication_and_toggle() {
    let mut mgr = PinWindowManager::default();
    assert_eq!(mgr.count(), 0);

    let first = mgr.toggle(sample(101, "Alpha", 10));
    assert!(matches!(first, PinToggleOutcome::Pinned(ref i) if i.hwnd == 101));
    assert!(mgr.mark_pinned(sample(202, "Beta", 20)));
    assert!(!mgr.mark_pinned(sample(101, "Alpha Updated", 15)));
    assert_eq!(mgr.count(), 2);
    assert!(mgr.is_pinned(101));
    assert!(mgr.is_pinned(202));

    let ordered = mgr.list_pinned();
    assert_eq!(ordered[0].title, "Alpha Updated");
    assert_eq!(ordered[1].title, "Beta");

    let unpinned = mgr.toggle(sample(101, "Ignored", 30));
    assert!(matches!(
        unpinned,
        PinToggleOutcome::Unpinned { hwnd: 101, title } if title == "Alpha Updated"
    ));
    assert_eq!(mgr.count(), 1);
    assert!(!mgr.is_pinned(101));
}

#[test]
fn unpin_destroy_and_clear_all_clean_state_completely() {
    let mut mgr = PinWindowManager::default();
    mgr.mark_pinned(sample(1, "One", 1));
    mgr.mark_pinned(sample(2, "Two", 2));
    mgr.mark_pinned(sample(3, "Three", 3));

    assert_eq!(mgr.mark_unpinned(1).map(|i| i.hwnd), Some(1));
    assert_eq!(mgr.mark_unpinned(1), None);
    assert_eq!(mgr.remove_destroyed(2).map(|i| i.hwnd), Some(2));
    assert_eq!(mgr.remove_destroyed(99), None);

    let drained = mgr.clear_all();
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].hwnd, 3);
    assert_eq!(mgr.count(), 0);
    assert!(mgr.list_pinned().is_empty());
}
