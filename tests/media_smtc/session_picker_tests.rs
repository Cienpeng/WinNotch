use super::*;

#[test]
fn ignores_browsers_by_default_and_prefers_dedicated_music_clients() {
    let filter = SessionFilterConfig::new();
    let candidates = vec![
        SessionCandidate::new(0, "chrome.exe")
            .with_playing(true)
            .with_system_current(true),
        SessionCandidate::new(1, "QQMusic.exe").with_playing(false),
    ];

    assert_eq!(pick_best_session(&candidates, &filter, None), Some(1));

    let browser_only = vec![SessionCandidate::new(0, "msedge.exe").with_playing(true)];
    assert_eq!(pick_best_session(&browser_only, &filter, None), None);

    let allow_browser = SessionFilterConfig::new().with_ignore_browser_sessions(false);
    assert_eq!(
        pick_best_session(&browser_only, &allow_browser, None),
        Some(0)
    );
}

#[test]
fn dedicated_music_client_beats_playing_browser_even_when_browsers_allowed() {
    let filter = SessionFilterConfig::new().with_ignore_browser_sessions(false);
    let candidates = vec![
        SessionCandidate::new(0, "chrome.exe")
            .with_playing(true)
            .with_system_current(true),
        SessionCandidate::new(1, "cloudmusic.exe").with_playing(false),
    ];
    assert_eq!(pick_best_session(&candidates, &filter, None), Some(1));
}

#[test]
fn playing_dedicated_beats_paused_and_sticky_breaks_ties() {
    let filter = SessionFilterConfig::new();
    let candidates = vec![
        SessionCandidate::new(0, "QQMusic.exe").with_playing(false),
        SessionCandidate::new(1, "Spotify.exe").with_playing(true),
    ];
    assert_eq!(
        pick_best_session(&candidates, &filter, Some("QQMusic.exe")),
        Some(1)
    );

    let tied = vec![
        SessionCandidate::new(0, "QQMusic.exe").with_playing(false),
        SessionCandidate::new(1, "Spotify.exe").with_playing(false),
    ];
    assert_eq!(
        pick_best_session(&tied, &filter, Some("Spotify.exe")),
        Some(1)
    );
}

#[test]
fn excludes_closed_sessions_and_formats_friendly_names() {
    let filter = SessionFilterConfig::new();
    let candidates = vec![
        SessionCandidate::new(0, "QQMusic.exe")
            .with_playing(true)
            .with_closed(true),
    ];
    assert_eq!(pick_best_session(&candidates, &filter, None), None);

    assert_eq!(friendly_app_name("QQMusic.exe"), "QQ音乐");
    assert_eq!(friendly_app_name("cloudmusic.exe"), "网易云音乐");
    assert_eq!(
        friendly_app_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
        "Spotify"
    );
    assert_eq!(friendly_app_name("CustomPlayer.exe"), "CustomPlayer");
    assert_eq!(friendly_app_name(""), "媒体会话");
}
