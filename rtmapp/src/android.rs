//! The Android entry: `android_main`, which android-activity calls on its own thread once the
//! activity is up. The app's directory (`config.toml`, `locks/`) is the one Android reports.

use std::ffi::c_void;
use std::sync::{Arc, LazyLock, Mutex};

use android_activity::AndroidApp;
use android_activity::ndk::configuration::UiModeNight;
use eframe::egui;
use todotxt::LockDir;

use crate::insets::Insets;
use crate::{app::App, update};

/// What the activity reports. One for the process: a JNI function has no other way to reach the
/// app, and the activity reports before the first frame.
static INSETS: LazyLock<Arc<Insets>> = LazyLock::new(Arc::default);

/// The running app's context, for the repaint a report asks for. Each creator replaces it.
static CONTEXT: Mutex<Option<egui::Context>> = Mutex::new(None);

/// `Insets.set` of the Kotlin package `com.brcha.rtm`: the window's insets in pixels. Called on
/// Android's main thread, so it returns at once.
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub extern "system" fn Java_com_brcha_rtm_Insets_set(
    _env: *mut c_void,
    _class: *mut c_void,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) {
    INSETS.set(left, top, right, bottom);
    if let Some(ctx) = &*CONTEXT.lock().unwrap() {
        ctx.request_repaint();
    }
}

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
            *CONTEXT.lock().unwrap() = Some(cc.egui_ctx.clone());
            cc.egui_ctx.options_mut(|o| {
                o.fallback_theme = if dark {
                    egui::Theme::Dark
                } else {
                    egui::Theme::Light
                }
            });
            Ok(Box::new(
                App::with_config(
                    cc,
                    dir.join("config.toml"),
                    update::url(),
                    LockDir::Supplied(dir.join("locks")),
                )
                .with_insets(INSETS.clone()),
            ))
        }),
    );
    if let Err(e) = result {
        log::error!("the app failed: {e}");
    }
}
