//! The Android entry and both ways between the activity and the app: `android_main`, which
//! android-activity calls on its own thread once the activity is up, the reports the activity
//! makes and the calls into it. The app's directory (`config.toml`, `locks/`) is the one Android
//! reports.

use std::ffi::c_void;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use android_activity::AndroidApp;
use android_activity::ndk::configuration::UiModeNight;
use eframe::egui;
use jni::objects::{JObject, JString, JValue};
use jni::sys::{jboolean, jobject};
use jni::vm::JavaVM;
use jni::{Env, jni_sig, jni_str};
use todotxt::LockDir;

use crate::clipboard::Pasted;
use crate::insets::Insets;
use crate::{app::App, update};

/// What the activity reports. One for the process: a JNI function has no other way to reach the
/// app, and the activity reports before the first frame.
static INSETS: LazyLock<Arc<Insets>> = LazyLock::new(Arc::default);

/// The running app's context, for the repaint a report asks for. Each creator replaces it.
static CONTEXT: Mutex<Option<egui::Context>> = Mutex::new(None);

/// The theme the activity was last told the app shows.
static SHOWN: Mutex<Option<egui::Theme>> = Mutex::new(None);

/// The process's handle on the activity, for the calls into it.
static APP: OnceLock<AndroidApp> = OnceLock::new();

/// A text read from Android's clipboard, until the app takes it.
static PASTED: LazyLock<Arc<Pasted>> = LazyLock::new(Arc::default);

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

/// winit reports no system theme on Android, so this is what Follow system resolves to.
fn set_system_theme(ctx: &egui::Context, dark: bool) {
    let theme = if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.options_mut(|o| o.fallback_theme = theme);
}

/// `SystemTheme.set` of the Kotlin package: the system's setting after a change. Called on
/// Android's main thread, so it returns at once.
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub extern "system" fn Java_com_brcha_rtm_SystemTheme_set(
    _env: *mut c_void,
    _class: *mut c_void,
    dark: jboolean,
) {
    if let Some(ctx) = &*CONTEXT.lock().unwrap() {
        set_system_theme(ctx, dark);
        ctx.request_repaint();
    }
}

/// Runs `call` on the activity, from the app's thread, which android-activity has attached to the
/// VM. A failure is logged and gives `None`.
fn on_activity<T>(call: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<T>) -> Option<T> {
    let app = APP.get()?;
    JavaVM::singleton()
        .and_then(|vm| {
            vm.attach_current_thread(|env| {
                // SAFETY: the activity's reference stays valid while the app runs, and this wrapper
                // does not release it.
                let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr() as jobject) };
                let result = call(env, &activity);
                if result.is_err() {
                    env.exception_clear();
                }
                result
            })
        })
        .inspect_err(|e| log::error!("a call to the activity failed: {e}"))
        .ok()
}

/// Reads Android's clipboard for the next frame to paste.
pub fn paste(ctx: &egui::Context) {
    let text = on_activity(|env, activity| {
        let text = env
            .call_method(
                activity,
                jni_str!("clipboardText"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        env.cast_local::<JString>(text)?.try_to_string(env)
    });
    if let Some(text) = text {
        PASTED.set(text);
        ctx.request_repaint();
    }
}

/// Tells the activity what the frame changed: the theme shown, for the navigation bar's buttons,
/// and what was copied, for Android's clipboard.
pub fn frame_done(ctx: &egui::Context) {
    let theme = ctx.theme();
    if SHOWN.lock().unwrap().replace(theme) != Some(theme) {
        on_activity(|env, activity| {
            let dark = JValue::Bool(theme == egui::Theme::Dark);
            env.call_method(activity, jni_str!("setBars"), jni_sig!("(Z)V"), &[dark])?;
            Ok(())
        });
    }
    let copied: Vec<String> = ctx.output(|o| {
        (o.commands.iter())
            .filter_map(|command| match command {
                egui::OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            })
            .collect()
    });
    for text in copied {
        on_activity(|env, activity| {
            let text = env.new_string(&text)?;
            env.call_method(
                activity,
                jni_str!("setClipboardText"),
                jni_sig!("(Ljava/lang/String;)V"),
                &[JValue::Object(&text)],
            )?;
            Ok(())
        });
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
    // Before anything touches the library: the only Git configuration outside a clone, which keeps
    // the default identity of the commits.
    if let Err(e) = rtmsync::set_config_home(&dir) {
        log::error!("no Git configuration of the app's own: {e}");
    }
    let dark = app.config().ui_mode_night() == UiModeNight::Yes;
    // Set once: the process ends with its activity.
    let _ = APP.set(app.clone());
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };
    let result = eframe::run_native(
        "rtmapp",
        options,
        Box::new(move |cc| {
            *CONTEXT.lock().unwrap() = Some(cc.egui_ctx.clone());
            set_system_theme(&cc.egui_ctx, dark);
            Ok(Box::new(
                App::with_config(
                    cc,
                    dir.join("config.toml"),
                    update::url(),
                    LockDir::Supplied(dir.join("locks")),
                    None,
                )
                .with_platform(INSETS.clone(), PASTED.clone()),
            ))
        }),
    );
    if let Err(e) = result {
        log::error!("the app failed: {e}");
    }
}
