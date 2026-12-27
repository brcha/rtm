//! The clipboard of the text fields.

use eframe::egui;

/// The one place a paste is asked for; it arrives as a later frame's `Event::Paste`.
pub fn request_paste(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
}
