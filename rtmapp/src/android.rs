//! The Android entry: `android_main`, which android-activity calls on its own thread once the
//! activity is up. The app's directory (`config.toml`, `locks/`) is the one Android reports.

use android_activity::AndroidApp;
use android_activity::ndk::configuration::UiModeNight;
use eframe::egui;
use todotxt::LockDir;

use crate::{app::App, update};

#[unsafe(no_mangle)]
pub fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("rtm")
            .with_max_level(log::LevelFilter::Info),
    );
    // A panic prints nowhere on Android.
    std::panic::set_hook(Box::new(|info| log::error!("panic: {info}")));
    let Some(dir) = app.internal_data_path() else {
        log::error!("Android reports no data directory for the app");
        return;
    };
    log::info!("app directory: {}", dir.display());
    let dark = app.config().ui_mode_night() == UiModeNight::Yes;
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };
    let result = eframe::run_native(
        "rtmapp",
        options,
        Box::new(move |cc| {
            // winit reports no system theme on Android, so this is what Follow system resolves
            // to. Read once, at start.
            cc.egui_ctx.options_mut(|o| {
                o.fallback_theme = if dark {
                    egui::Theme::Dark
                } else {
                    egui::Theme::Light
                }
            });
            Ok(Box::new(App::with_config(
                cc,
                dir.join("config.toml"),
                update::url(),
                LockDir::Supplied(dir.join("locks")),
            )))
        }),
    );
    if let Err(e) = result {
        log::error!("the app failed: {e}");
    }
}
