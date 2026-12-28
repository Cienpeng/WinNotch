use super::WindowSlot;

#[test]
fn empty_slot_begin_teardown_returns_none() {
    let mut slot: WindowSlot<(), u32, &'static str> = WindowSlot::new();
    assert!(!slot.has_window());
    assert!(slot.platform().is_none());
    assert!(slot.begin_teardown().is_none());
    assert!(slot.take().is_none());
    assert!(slot.take_if_teardown_gen(0).is_none());
}

#[test]
fn cancel_teardown_blocks_stale_generation_teardown() {
    let mut slot: WindowSlot<(), u32, &'static str> = WindowSlot::new();
    let hwnd = win_platform::PlatformWindowHandle::new(0x1234);
    slot.set_platform(hwnd);
    slot.set(42, "view");
    assert!(slot.has_window());
    assert_eq!(slot.get(), Some((42, "view")));

    let gen1 = slot
        .begin_teardown()
        .expect("occupied slot starts teardown");
    // Re-showing before timer fires cancels teardown and advances generation.
    slot.cancel_teardown();
    assert!(slot.take_if_teardown_gen(gen1).is_none());
    assert!(slot.has_window());
    assert_eq!(slot.platform(), Some(hwnd));

    // A second hide starts a fresh generation that cleanly tears down the slot.
    let gen2 = slot.begin_teardown().expect("second teardown starts");
    assert_ne!(gen1, gen2);
    assert_eq!(slot.take_if_teardown_gen(gen2), Some(42));
    assert!(!slot.has_window());
    assert!(slot.platform().is_none());
    assert!(slot.get().is_none());
}

#[test]
fn setting_new_window_invalidates_prior_teardown_generation() {
    let mut slot: WindowSlot<(), u32, &'static str> = WindowSlot::new();
    slot.set(1, "v1");
    let gen1 = slot.begin_teardown().expect("teardown gen1");
    slot.set(2, "v2");
    assert!(slot.take_if_teardown_gen(gen1).is_none());
    assert_eq!(slot.get(), Some((2, "v2")));
    assert_eq!(slot.take(), Some(2));
    assert!(!slot.has_window());
}
