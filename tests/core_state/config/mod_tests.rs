use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn empty_and_legacy_toml_load_with_safe_defaults() {
    let empty: AppConfig = toml::from_str("").expect("empty TOML parses");
    assert_eq!(empty, AppConfig::default());

    let legacy = r#"
avoid_mode = "GhostAvoid"
idle_mode = "SystemBar"
ui_scale = "X115"
ignore_browser_sessions = false
"#;
    let parsed: AppConfig = toml::from_str(legacy).expect("legacy TOML parses");
    assert_eq!(parsed.avoid_mode(), AvoidMode::GhostAvoid);
    assert_eq!(parsed.idle_mode(), IdleMode::SystemBar);
    assert_eq!(parsed.ui_scale(), UiScale::from_tenths(12));
    assert!(!parsed.dark_mode());
    assert!(!parsed.ignore_browser_sessions());
    assert!(!parsed.auto_start());
    assert!(parsed.features().media_lyrics());
    assert!(parsed.features().blackhole());
    assert!(parsed.features().clipboard());
    assert!(parsed.features().launcher());
    assert!(parsed.features().pin_window());
    assert!(parsed.features().pet());
    assert!(parsed.features().agent_status());
    assert!(parsed.features().sticky_note());
    assert!(parsed.features().file_lock());
    assert!(parsed.features().sticker_board());
    assert_eq!(parsed.agent().port(), DEFAULT_AGENT_PORT);
    assert_eq!(
        parsed.agent().done_display_secs(),
        DEFAULT_AGENT_DONE_DISPLAY_SECS
    );
    assert_eq!(
        parsed.agent().stale_working_secs(),
        DEFAULT_AGENT_STALE_WORKING_SECS
    );
    assert_eq!(parsed.pet().skin_id(), DEFAULT_PET_SKIN_ID);
    assert!(parsed.pet().show_in_music());
    assert!(parsed.needs_telemetry());
    assert_eq!(parsed.effective_hover_actions(), HoverAction::ALL.to_vec());
}

#[test]
fn partial_pet_config_and_telemetry_gating() {
    let partial: AppConfig =
        toml::from_str("[pet]\nshow_in_music = false\n").expect("partial pet config parses");
    assert_eq!(partial.pet().skin_id(), DEFAULT_PET_SKIN_ID);
    assert!(!partial.pet().show_in_music());
    assert!(partial.features().pet());
    assert!(partial.needs_telemetry());

    let mut cfg = partial;
    cfg.features_mut().set_enabled(FeatureId::Pet, false);
    cfg.set_idle_mode(IdleMode::MinimalNotch);
    assert!(!cfg.needs_telemetry());

    cfg.set_idle_mode(IdleMode::SystemBar);
    assert!(cfg.needs_telemetry());

    assert!(cfg.pet_mut().set_skin_id("custom_cat"));
    assert_eq!(cfg.pet().skin_id(), "custom_cat");
    assert!(!cfg.pet_mut().set_skin_id("custom_cat"));
    assert!(cfg.pet_mut().set_skin_id("   "));
    assert_eq!(cfg.pet().skin_id(), DEFAULT_PET_SKIN_ID);
}

#[test]
fn partial_features_table_defaults_missing_keys_to_true() {
    let raw = r#"
[features]
launcher = false
"#;
    let parsed: AppConfig = toml::from_str(raw).expect("partial features parses");
    assert!(!parsed.features().launcher());
    assert!(parsed.features().media_lyrics());
    assert!(parsed.features().blackhole());
    assert!(parsed.features().clipboard());
    assert!(parsed.features().pin_window());
    assert!(parsed.features().pet());
    assert!(parsed.features().agent_status());
    assert!(parsed.features().sticky_note());
    assert!(parsed.features().file_lock());
    assert!(parsed.features().sticker_board());
    assert_eq!(
        parsed.features().clipboard_max_items(),
        CLIPBOARD_DEFAULT_ITEMS
    );
    assert_eq!(
        parsed.features().clipboard_image_cache_mb(),
        CLIPBOARD_DEFAULT_IMAGE_CACHE_MB
    );
    assert_eq!(
        parsed.effective_hover_actions(),
        vec![HoverAction::Sidebar, HoverAction::Settings]
    );
}

#[test]
fn clipboard_limits_clamp_on_deserialize_and_set() {
    let over: AppConfig =
        toml::from_str("[features]\nclipboard_max_items = 9999\nclipboard_image_cache_mb = 512\n")
            .expect("over-limit TOML parses");
    assert_eq!(over.features().clipboard_max_items(), CLIPBOARD_MAX_ITEMS);
    assert_eq!(
        over.features().clipboard_image_cache_mb(),
        CLIPBOARD_MAX_IMAGE_CACHE_MB
    );

    let under: AppConfig =
        toml::from_str("[features]\nclipboard_max_items = 0\nclipboard_image_cache_mb = 0\n")
            .expect("under-limit TOML parses");
    assert_eq!(under.features().clipboard_max_items(), CLIPBOARD_MIN_ITEMS);
    assert_eq!(
        under.features().clipboard_image_cache_mb(),
        CLIPBOARD_MIN_IMAGE_CACHE_MB
    );

    let mut cfg = AppConfig::default();
    assert_eq!(cfg.features().clipboard_max_items(), 100);
    assert_eq!(cfg.features().clipboard_image_cache_mb(), 100);
    assert!(cfg.features_mut().set_clipboard_max_items(800));
    assert_eq!(cfg.features().clipboard_max_items(), 500);
    assert!(!cfg.features_mut().set_clipboard_max_items(500));
    assert!(cfg.features_mut().set_clipboard_image_cache_mb(0));
    assert_eq!(cfg.features().clipboard_image_cache_mb(), 1);
    assert!(cfg.features_mut().set_clipboard_image_cache_mb(999));
    assert_eq!(cfg.features().clipboard_image_cache_mb(), 200);
}

#[test]
fn hover_actions_filter_when_backing_features_disabled() {
    let mut cfg = AppConfig::new();
    cfg.features_mut().set_enabled(FeatureId::Blackhole, false);
    assert!(cfg.features().has_any_sidebar_feature());
    assert!(HoverAction::Sidebar.is_available_under(cfg.features()));

    cfg.features_mut().set_enabled(FeatureId::Clipboard, false);
    assert!(cfg.features().has_any_sidebar_feature());
    assert!(HoverAction::Sidebar.is_available_under(cfg.features()));

    cfg.features_mut().set_enabled(FeatureId::StickyNote, false);
    assert!(cfg.features().has_any_sidebar_feature());
    assert!(HoverAction::Sidebar.is_available_under(cfg.features()));

    cfg.features_mut().set_enabled(FeatureId::FileLock, false);
    assert!(cfg.features().has_any_sidebar_feature());
    assert!(HoverAction::Sidebar.is_available_under(cfg.features()));

    cfg.features_mut()
        .set_enabled(FeatureId::StickerBoard, false);
    assert!(!cfg.features().has_any_sidebar_feature());
    assert!(!HoverAction::Sidebar.is_available_under(cfg.features()));
    assert_eq!(
        cfg.effective_hover_actions(),
        vec![HoverAction::Launcher, HoverAction::Settings]
    );

    cfg.features_mut().set_enabled(FeatureId::Launcher, false);
    assert_eq!(cfg.effective_hover_actions(), vec![HoverAction::Settings]);

    assert!(cfg.hover_mut().set_selected(HoverAction::Settings, false));
    assert!(cfg.effective_hover_actions().is_empty());
}

#[test]
fn atomic_save_and_load_round_trip_and_reset_defaults() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("win_notch_cfg_test_{nanos}"));
    let path = dir.join("config.toml");

    let mut cfg = AppConfig::new()
        .with_avoid_mode(AvoidMode::AlwaysVisible)
        .with_idle_mode(IdleMode::AutoHide)
        .with_ui_scale(UiScale::from_tenths(14))
        .with_dark_mode(true)
        .with_auto_start(true)
        .with_ignore_browser_sessions(false);
    cfg.features_mut().set_enabled(FeatureId::PinWindow, false);
    cfg.pet_mut().set_show_in_music(false);
    cfg.pet_mut().set_skin_id("alt_skin");
    cfg.agent_mut().set_port(27190);
    cfg.agent_mut().set_done_display_secs(20);
    cfg.agent_mut().set_stale_working_secs(600);
    cfg.hover_mut().set_selected(HoverAction::Launcher, false);

    cfg.save_to_path(&path).expect("save_to_path succeeds");
    let loaded = AppConfig::load_from_path(&path).expect("load_from_path succeeds");
    assert_eq!(loaded, cfg);

    let mut reset = loaded;
    reset.reset_defaults();
    assert_eq!(reset, AppConfig::default());

    let missing =
        AppConfig::load_from_path(&dir.join("absent.toml")).expect("missing file returns default");
    assert_eq!(missing, AppConfig::default());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn partial_agent_config_defaults_and_sanitizes_zero_values() {
    let partial: AppConfig =
        toml::from_str("[agent]\nport = 28888\n").expect("partial agent config parses");
    assert_eq!(partial.agent().port(), 28888);
    assert_eq!(
        partial.agent().done_display_secs(),
        DEFAULT_AGENT_DONE_DISPLAY_SECS
    );
    assert_eq!(
        partial.agent().stale_working_secs(),
        DEFAULT_AGENT_STALE_WORKING_SECS
    );

    let sanitized: AppConfig =
        toml::from_str("[agent]\nport = 0\ndone_display_secs = 0\nstale_working_secs = 0\n")
            .expect("zero agent config parses");
    assert_eq!(sanitized.agent().port(), DEFAULT_AGENT_PORT);
    assert_eq!(sanitized.agent().done_display_secs(), 1);
    assert_eq!(sanitized.agent().stale_working_secs(), 1);
}

#[test]
fn ui_scale_clamps_steps_and_deserializes_numeric_or_legacy() {
    assert_eq!(UiScale::from_factor(0.1), UiScale::MIN);
    assert_eq!(UiScale::from_factor(0.8), UiScale::from_tenths(8));
    assert_eq!(UiScale::from_factor(1.24), UiScale::from_tenths(12));
    assert_eq!(UiScale::from_factor(1.26), UiScale::from_tenths(13));
    assert_eq!(UiScale::from_factor(2.5), UiScale::MAX);
    assert_eq!(UiScale::from_factor(f32::NAN), UiScale::default());

    assert_eq!(UiScale::MIN.decrement(), UiScale::MIN);
    assert_eq!(UiScale::MIN.increment(), UiScale::from_tenths(9));
    assert_eq!(UiScale::MAX.increment(), UiScale::MAX);
    assert_eq!(UiScale::MAX.decrement(), UiScale::from_tenths(14));
    assert_eq!(UiScale::from_tenths(10).format_value(), "1.0");
    assert_eq!(UiScale::from_tenths(15).label(), "1.5x");

    let numeric: AppConfig = toml::from_str("ui_scale = 1.4\ndark_mode = true\n")
        .expect("numeric ui_scale parses");
    assert_eq!(numeric.ui_scale(), UiScale::from_tenths(14));
    assert!(numeric.dark_mode());

    let clamped: AppConfig = toml::from_str("ui_scale = 3.0\n").expect("clamped ui_scale parses");
    assert_eq!(clamped.ui_scale(), UiScale::MAX);
}
