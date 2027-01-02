//! The Android entry and both ways between the activity and the app: `android_main`, which
//! android-activity calls on its own thread once the activity is up, the reports the activity
//! makes and the calls into it. The app's directory (`config.toml`, `locks/`) is the one Android
//! reports. A report returns at once; only `Leave.pause` and `Leave.finish` wait, for the app and
//! for its Git work.

use std::ffi::c_void;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use android_activity::AndroidApp;
use android_activity::ndk::configuration::UiModeNight;
use eframe::egui;
use jni::objects::{JByteArray, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, jobject};
use jni::vm::JavaVM;
use jni::{Env, EnvUnowned, Outcome, jni_sig, jni_str};
use todotxt::LockDir;

use crate::access::{self, Keystore};
use crate::clipboard::Pasted;
use crate::insets::Insets;
use crate::leave::Leave;
use crate::{app::App, update};

/// What the activity reports. One for the process: a JNI function has no other way to reach the
/// app, and the activity reports before the first frame.
static INSETS: LazyLock<Arc<Insets>> = LazyLock::new(Arc::default);

/// The running app's context, for the repaint a report asks for. Each creator replaces it.
static CONTEXT: Mutex<Option<egui::Context>> = Mutex::new(None);

/// The running app's `Leave`. Each creator replaces it.
static LEAVE: Mutex<Option<Arc<Leave>>> = Mutex::new(None);

/// How long `Leave.pause` holds Android's main thread: under the 500 ms Android waits for a pause
/// before it shows the next screen.
const PAUSE_LIMIT: Duration = Duration::from_millis(400);

/// How long `Leave.finish` waits for Git work before the process ends: under the 10 s Android
/// waits for a destroy.
const FINISH_LIMIT: Duration = Duration::from_secs(5);

/// The theme the activity was last told the app shows.
static SHOWN: Mutex<Option<egui::Theme>> = Mutex::new(None);

/// The process's handle on the activity, for the calls into it.
static APP: OnceLock<AndroidApp> = OnceLock::new();

/// A text read from Android's clipboard, until the app takes it.
static PASTED: LazyLock<Arc<Pasted>> = LazyLock::new(Arc::default);

/// The lock's answer, until the app takes it: a code of `access` and its bytes.
static ANSWER: Mutex<Option<(i32, Vec<u8>)>> = Mutex::new(None);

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

/// `Leave.pause` of the Kotlin package: the activity is being paused. Called on Android's main
/// thread, which it holds until the app has written its changes and queued its syncs, at most
/// `PAUSE_LIMIT`: the app's frames may stop once the pause is done.
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub extern "system" fn Java_com_brcha_rtm_Leave_pause(_env: *mut c_void, _class: *mut c_void) {
    // Cloned, so that the static is not locked during the wait.
    let Some(leave) = LEAVE.lock().unwrap().clone() else {
        return;
    };
    let start = Instant::now();
    leave.ask();
    if let Some(ctx) = &*CONTEXT.lock().unwrap() {
        ctx.request_repaint();
    }
    let outcome = if leave.wait_handled(PAUSE_LIMIT) {
        "handled"
    } else {
        "not handled"
    };
    log::info!("leave: {outcome} after {} ms", start.elapsed().as_millis());
}

/// `Leave.resume` of the Kotlin package: the activity is in front again.
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub extern "system" fn Java_com_brcha_rtm_Leave_resume(_env: *mut c_void, _class: *mut c_void) {
    if let Some(leave) = &*LEAVE.lock().unwrap() {
        leave.resumed();
    }
    // A sync that came due while away runs now.
    if let Some(ctx) = &*CONTEXT.lock().unwrap() {
        ctx.request_repaint();
    }
}

/// `Leave.finish` of the Kotlin package: the activity is being destroyed. Called on Android's main
/// thread, which it holds until the running and queued Git work has ended, at most `FINISH_LIMIT`.
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub extern "system" fn Java_com_brcha_rtm_Leave_finish(_env: *mut c_void, _class: *mut c_void) {
    let Some(leave) = LEAVE.lock().unwrap().clone() else {
        return;
    };
    let start = Instant::now();
    let outcome = if leave.wait_idle(FINISH_LIMIT) {
        "ended"
    } else {
        "still running"
    };
    let waited = start.elapsed().as_millis();
    log::info!("destroy: Git work {outcome} after {waited} ms");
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

fn answer(code: i32, bytes: Vec<u8>) {
    *ANSWER.lock().unwrap() = Some((code, bytes));
    if let Some(ctx) = &*CONTEXT.lock().unwrap() {
        ctx.request_repaint();
    }
}

/// `Lock.done` of the Kotlin package: the answer to `wrap` or `unwrap`. Called on the lock's thread
/// or on Android's main one, so it returns at once.
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub extern "system" fn Java_com_brcha_rtm_Lock_done<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    code: jint,
    bytes: JByteArray<'local>,
) {
    log::info!("lock: answer {code}");
    let read = env.with_env(|env| -> jni::errors::Result<Vec<u8>> {
        if bytes.is_null() {
            return Ok(Vec::new());
        }
        env.convert_byte_array(&bytes)
    });
    match read.into_outcome() {
        Outcome::Ok(bytes) => answer(code, bytes),
        // Never empty bytes under `code`: an empty data key would discard the store.
        _ => answer(
            access::FAILED,
            b"the phone's answer could not be read.".to_vec(),
        ),
    }
}

/// The phone's side of the lock: the activity's methods, answered through `Lock.done`.
struct Phone;

impl Keystore for Phone {
    fn secure(&self) -> bool {
        on_activity(|env, activity| {
            env.call_method(activity, jni_str!("lockSecure"), jni_sig!("()Z"), &[])?
                .z()
        })
        .unwrap_or(false)
    }

    fn wrap(&self, key: &[u8]) {
        start_lock(|env, activity| {
            let key = env.byte_array_from_slice(key)?;
            env.call_method(
                activity,
                jni_str!("lockWrap"),
                jni_sig!("([B)V"),
                &[JValue::Object(&key)],
            )?;
            Ok(())
        });
    }

    fn unwrap(&self, wrapped: &[u8], ask: bool) {
        start_lock(|env, activity| {
            let wrapped = env.byte_array_from_slice(wrapped)?;
            env.call_method(
                activity,
                jni_str!("lockUnwrap"),
                jni_sig!("([BZ)V"),
                &[JValue::Object(&wrapped), JValue::Bool(ask)],
            )?;
            Ok(())
        });
    }

    fn poll(&self) -> Option<(i32, Vec<u8>)> {
        ANSWER.lock().unwrap().take()
    }
}

/// A call that starts the lock's work; one that does not arrive is answered here.
fn start_lock(call: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<()>) {
    if on_activity(call).is_none() {
        answer(
            access::FAILED,
            b"the phone's lock could not be reached.".to_vec(),
        );
    }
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
            let app = App::with_config(
                cc,
                dir.join("config.toml"),
                update::url(),
                LockDir::Supplied(dir.join("locks")),
                Some(Box::new(Phone)),
            )
            .with_platform(INSETS.clone(), PASTED.clone());
            *LEAVE.lock().unwrap() = Some(app.leave());
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = result {
        log::error!("the app failed: {e}");
    }
}
