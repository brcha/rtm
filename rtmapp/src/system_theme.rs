//! The desktop's colour scheme from the XDG Settings portal, because winit reports no system theme
//! on Linux. Remove this module when winit does.

use std::sync::mpsc;
use std::time::Duration;

use eframe::egui;
use zbus::zvariant::{OwnedValue, Value};

const NAMESPACE: &str = "org.freedesktop.appearance";
const KEY: &str = "color-scheme";

/// The longest `watch` waits for the portal's first answer: the first frame should already have
/// the system's theme, but a portal that is slow to answer must not keep the window away.
const FIRST_ANSWER: Duration = Duration::from_millis(200);

/// Dark when `value` is the number 1 (the desktop prefers dark), light for 0 (no preference), 2
/// (prefers light), any other number and any other type. The value arrives in one variant layer
/// from `SettingChanged` and in two from `Read`.
fn theme_of(value: &Value) -> egui::Theme {
    match value {
        Value::Value(inner) => theme_of(inner),
        Value::U32(1) => egui::Theme::Dark,
        _ => egui::Theme::Light,
    }
}

/// On Linux egui's `system_theme` is always `None`, so `fallback_theme` is what Follow system
/// resolves to.
fn apply(ctx: &egui::Context, value: &Value) {
    let theme = theme_of(value);
    log::debug!("the portal's colour scheme is {value:?}: {theme:?}");
    ctx.options_mut(|o| o.fallback_theme = theme);
    ctx.request_repaint();
}

/// Follows the portal's colour scheme from a thread of its own. Light until the portal says dark,
/// and when no portal answers.
pub fn watch(ctx: &egui::Context) {
    ctx.options_mut(|o| o.fallback_theme = egui::Theme::Light);
    let (first, answered) = mpsc::channel();
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new()
        .name("system-theme".to_owned())
        .spawn(move || {
            if let Err(e) = follow(&ctx, &first) {
                log::debug!("the system theme is not followed: {e}");
            }
        });
    if let Err(e) = spawned {
        log::debug!("the system theme is not followed: {e}");
        return;
    }
    // A thread that fails drops its sender, which ends the wait at once.
    let _ = answered.recv_timeout(FIRST_ANSWER);
}

fn follow(ctx: &egui::Context, first: &mpsc::Sender<()>) -> zbus::Result<()> {
    let connection = zbus::blocking::Connection::session()?;
    let portal = zbus::blocking::Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )?;
    // Subscribed before the first read, so a change between the two is not lost.
    let changes = portal.receive_signal("SettingChanged")?;
    // `Read`, not `ReadOne`: portals before interface version 2 (Ubuntu 22.04) have only `Read`.
    let current: OwnedValue = portal.call("Read", &(NAMESPACE, KEY))?;
    apply(ctx, &current);
    // The wait in `watch` may be over already.
    let _ = first.send(());
    for change in changes {
        // One signal that does not decode must not end the following for the rest of the run.
        let Ok((namespace, key, value)) =
            change.body().deserialize::<(String, String, OwnedValue)>()
        else {
            continue;
        };
        if namespace == NAMESPACE && key == KEY {
            apply(ctx, &value);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/system_theme_scheme_tests.rs"]
mod scheme_tests;
