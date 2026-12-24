use super::*;
use crate::theme::NOTCH_SHAPE_PARAMS;

#[test]
fn spring_settles_to_target_cleanly() {
    let mut spring = NotchSpring::new(230.0, 36.0);
    spring.set_target(460.0, 140.0);
    for _ in 0..240 {
        if !spring.step(1.0 / 60.0) {
            break;
        }
    }
    assert!(spring.is_settled());
    assert!((spring.width() - 460.0).abs() < 0.01);
    assert!((spring.height() - 140.0).abs() < 0.01);
}

#[test]
fn resolved_geometry_adapts_cleanly_across_idle_lyrics_and_expanded() {
    let collapsed = NotchShapeInput {
        body_width: 180.0,
        height: 0.0,
        ui_scale: 1.0,
        params: NOTCH_SHAPE_PARAMS,
    };
    assert!(collapsed.resolved_geometry(980.0).is_none());

    let lyrics = NotchShapeInput {
        body_width: 350.0,
        height: 56.0,
        ui_scale: 1.0,
        params: NOTCH_SHAPE_PARAMS,
    }
    .resolved_geometry(980.0)
    .expect("baseline lyrics geometry should resolve");
    assert!((lyrics.top_width - 462.0).abs() < 0.01);
    assert!((lyrics.wall_h - 18.5).abs() < 0.01);
    assert!((lyrics.content_pad_x - 41.15).abs() < 0.01);

    let idle = NotchShapeInput {
        body_width: 230.0,
        height: 36.0,
        ui_scale: 1.0,
        params: NOTCH_SHAPE_PARAMS,
    }
    .resolved_geometry(980.0)
    .expect("compact idle geometry should resolve");
    assert!(idle.rty + idle.rby < 36.0);
    assert!(idle.wall_h > 0.0);
    let expected_cs = 36.0 / 56.0;
    assert!((idle.rtx - 23.0 * expected_cs).abs() < 0.01);
    assert!((idle.slope - 6.0 * expected_cs).abs() < 0.01);

    let expanded = NotchShapeInput {
        body_width: 460.0 * 1.3,
        height: 140.0 * 1.3,
        ui_scale: 1.3,
        params: NOTCH_SHAPE_PARAMS,
    }
    .resolved_geometry(980.0)
    .expect("1.3x expanded geometry should fit inside 980px canvas");
    assert!((expanded.rtx - 23.0 * 1.3).abs() < 0.01);
    assert!((expanded.wall_h - (140.0 - 37.5) * 1.3).abs() < 0.01);
    assert!(expanded.top_width <= 980.0);
}
