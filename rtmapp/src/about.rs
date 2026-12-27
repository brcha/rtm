//! The About dialog, opened from the header's menu: the app's name, its version, and links to the
//! website, its problem report page and the licence.

use eframe::egui::{self, Align, Layout, RichText, Ui};

use crate::theme::{self, Palette};

const WEBSITE: &str = "https://rtm.brcha.com";
const REPORT: &str = "https://rtm.brcha.com/report/";
/// The licence page the website's footer links to.
const LICENCE: &str = "https://brcha.mit-license.org/@2023";

/// The modal, framed like the other dialogs. Returns true when Close, Escape or a click on the
/// backdrop closed it.
pub fn show(ctx: &egui::Context, p: &Palette) -> bool {
    let mut close = false;
    let modal = theme::dialog(ctx, p, "about-dialog", 360.0, |ui| {
        close = contents(ui, p);
    });
    close || modal.should_close()
}

/// A link in a row `TOUCH` high for a finger, its hit area as high as the row.
fn link(ui: &mut Ui, p: &Palette, text: &str, url: &str) {
    let text = RichText::new(text).size(13.3).color(p.link);
    if !theme::touch(ui) {
        ui.hyperlink_to(text, url);
        return;
    }
    let row = egui::vec2(ui.available_width(), theme::TOUCH);
    ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
        let link = ui.hyperlink_to(text, url);
        let size = theme::hit_size(ui, link.rect.size());
        // The same widget, so the link's own click handling covers the whole area.
        let hit = egui::Rect::from_center_size(link.rect.center(), size);
        ui.interact(hit, link.id, egui::Sense::click());
    });
}

fn contents(ui: &mut Ui, p: &Palette) -> bool {
    ui.spacing_mut().item_spacing.y = 8.0;
    ui.label(
        RichText::new("Rusty Todo.txt Manager")
            .font(theme::bold(17.5))
            .color(p.text),
    );
    ui.label(
        RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
            .size(13.3)
            .color(p.muted),
    );
    ui.add_space(8.0);
    for (text, url) in [
        ("Website", WEBSITE),
        ("Report a problem", REPORT),
        ("MIT licence", LICENCE),
    ] {
        link(ui, p, text, url);
    }
    ui.add_space(16.0);
    let mut close = false;
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        close = theme::primary_button(ui, "Close").clicked();
    });
    close
}
