//! The clipboard of the text fields.

use std::sync::Mutex;

use eframe::egui;

/// A text waiting to be pasted: the platform's side writes it and the UI thread takes it.
#[derive(Default)]
pub struct Pasted(Mutex<Option<String>>);

impl Pasted {
    #[cfg(any(test, target_os = "android"))]
    pub fn set(&self, text: String) {
        *self.0.lock().unwrap() = Some(text);
    }

    pub fn take(&self) -> Option<String> {
        self.0.lock().unwrap().take()
    }
}

/// The one place a paste is asked for; it arrives as a later frame's `Event::Paste`.
pub fn request_paste(ctx: &egui::Context) {
    // egui-winit's clipboard on Android is a string of its own.
    #[cfg(target_os = "android")]
    crate::android::paste(ctx);
    #[cfg(not(target_os = "android"))]
    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
}
