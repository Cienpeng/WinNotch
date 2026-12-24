use super::*;

#[test]
fn physical_rect_contains_and_inflate_work() {
    let rect = PhysicalRect::new(100, 0, 200, 40);
    assert!(rect.contains(100, 0));
    assert!(rect.contains(299, 39));
    assert!(!rect.contains(300, 39));
    assert!(!rect.contains(150, 40));
    assert!(!rect.contains(99, 10));

    assert_eq!(rect.inflate(8, 10), PhysicalRect::new(92, 0, 216, 50));
    assert_eq!(
        rect.centered_top_subrect(100, 25),
        PhysicalRect::new(150, 0, 100, 25)
    );
    assert_eq!(
        rect.centered_top_subrect(260, 80),
        PhysicalRect::new(100, 0, 200, 40)
    );
}
