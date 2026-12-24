#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod hook_cli;
mod state;
mod theme;
mod tray;
mod ui;
mod windows;

#[cfg(feature = "logging")]
use tracing_subscriber::EnvFilter;

fn main() {
    if let Some(exit_code) = hook_cli::try_run_hook_cli() {
        std::process::exit(exit_code);
    }

    #[cfg(feature = "logging")]
    {
        let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
            EnvFilter::new(
                "win_notch=info,media_smtc=info,win_platform=info,lyrics=info,blackhole=info,clipboard=info,launcher=info,agent_status=info",
            )
        });
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }

    gpui_kit::application()
        .with_assets(assets::AppAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            if let Err(err) = windows::bootstrap(cx) {
                tracing::error!(?err, "failed to bootstrap WinNotch");
                cx.quit();
            }
        });
}
