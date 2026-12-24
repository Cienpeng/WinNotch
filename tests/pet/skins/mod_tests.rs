use super::*;

#[test]
fn registry_lookup_and_fallback_work() {
    assert!(!all_skins().is_empty());
    assert_eq!(default_skin().id(), "hakimi");
    assert_eq!(get_skin("hakimi").name(), "哈基米");
    assert_eq!(get_skin("missing_skin").id(), "hakimi");
}

#[test]
fn all_registered_skins_have_unique_ids_and_valid_frames() {
    let skins = all_skins();
    for (idx, skin) in skins.iter().enumerate() {
        assert!(!skin.id().is_empty(), "skin id must not be empty");
        assert!(!skin.name().is_empty(), "skin name must not be empty");
        assert!(
            skins.iter().take(idx).all(|prev| prev.id() != skin.id()),
            "duplicate skin id: {}",
            skin.id()
        );
        assert_eq!(get_skin(skin.id()).id(), skin.id());
        assert_eq!(skin.width(), 20);
        assert_eq!(skin.height(), 20);
        for pose in [
            PetPose::Idle,
            PetPose::Happy,
            PetPose::Drag,
            PetPose::Music,
            PetPose::Overload,
            PetPose::Sleep,
        ] {
            let count = skin.frame_count(pose);
            assert!(
                count >= 2,
                "skin {} pose {pose:?} should have at least 2 frames",
                skin.id()
            );
            for f in 0..count {
                let mut visible_pixels = 0;
                for y in 0..skin.height() {
                    let row = skin.row_at(pose, f, y).expect("row within bounds");
                    assert_eq!(
                        row.len(),
                        skin.width() as usize,
                        "skin {} pose {pose:?} frame {f} row {y} width mismatch",
                        skin.id()
                    );
                    for x in 0..skin.width() {
                        if skin.pixel_color(pose, f, x, y).is_some() {
                            visible_pixels += 1;
                        }
                    }
                }
                assert!(
                    visible_pixels > 0,
                    "skin {} pose {pose:?} frame {f} must be visible",
                    skin.id()
                );
            }
        }
    }
}
