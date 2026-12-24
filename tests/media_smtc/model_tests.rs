use std::time::Duration;

use super::*;

#[test]
fn snapshot_builders_and_session_state_work() {
    assert!(!MediaSessionState::NoSession.is_active());

    let anchor = Instant::now();
    let snapshot = MediaSnapshot::new("QQMusic.exe", "晴天", "周杰伦")
        .with_album("叶惠美")
        .with_status(PlaybackStatus::Playing)
        .with_duration_ms(269_000)
        .with_position_ms(12_000)
        .with_playback_rate(1.25)
        .with_timeline_anchor(anchor);

    assert_eq!(snapshot.source_app_id(), "QQMusic.exe");
    assert_eq!(snapshot.title(), "晴天");
    assert_eq!(snapshot.artist(), "周杰伦");
    assert_eq!(snapshot.album(), "叶惠美");
    assert_eq!(snapshot.status(), PlaybackStatus::Playing);
    assert_eq!(snapshot.duration_ms(), 269_000);
    assert_eq!(snapshot.position_ms(), 12_000);
    assert!((snapshot.playback_rate() - 1.25).abs() < 0.001);
    assert_eq!(
        snapshot.current_position_ms(anchor + Duration::from_millis(4_000)),
        17_000
    );

    let session = MediaSessionState::Active(snapshot);
    assert!(session.is_active());
}
