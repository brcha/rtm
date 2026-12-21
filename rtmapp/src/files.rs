//! The Files dialog of a platform without file dialogs: it lists the todo files of one directory,
//! opens one and creates one by name. Also the rules for the names in that directory.

use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::path::Path;

use eframe::egui::{self, Align, Key, Layout, RichText, Ui};

use crate::theme::{self, Palette};

/// What the dialog asks for.
pub enum Outcome {
    /// Open the file of this name.
    Open(String),
    /// Create the file named in the field.
    Create,
    Cancel,
}

/// The dialog's state: the files as last listed, the name typed so far and the line that says why
/// its last action failed.
#[derive(Default)]
pub struct FilesForm {
    pub rows: Vec<String>,
    pub name: String,
    pub error: Option<String>,
}

/// Whether `name` is the name of an archive, as `TodoLibrary::archive_path` writes them:
/// `done.txt`, or `<stem>.done.<extension>`.
fn reserved(name: &str) -> bool {
    name == "done.txt"
        || Path::new(name)
            .file_stem()
            .is_some_and(|stem| stem.to_string_lossy().ends_with(".done"))
}

/// The file name for what was typed, or why it cannot be one. Whether the name is taken is not
/// checked here: `create` finds out.
pub fn new_name(typed: &str) -> Result<String, String> {
    let name = typed.trim();
    if name.is_empty() {
        return Err("Enter a name for the file.".to_owned());
    }
    if name.contains(['/', '\\']) {
        return Err("A file name cannot contain / or \\.".to_owned());
    }
    if name.starts_with('.') {
        return Err("A file name cannot start with a dot.".to_owned());
    }
    let name = if name.to_lowercase().ends_with(".txt") {
        name.to_owned()
    } else {
        format!("{name}.txt")
    };
    if reserved(&name) {
        return Err("done.txt and names ending in .done.txt are kept for archives.".to_owned());
    }
    Ok(name)
}

/// The names of the `.txt` files in `dir` that are not archives, sorted. Directories, links and
/// names that are not valid Unicode are left out; a directory that cannot be read lists nothing.
pub fn list(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| {
            Path::new(name)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"))
                && !reserved(name)
        })
        .collect();
    names.sort();
    names
}

/// Creates `path` empty, and its directory when it is missing. Nothing is replaced: a file,
/// directory or link of that name is an error.
pub fn create(path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    todotxt::refuse_symlink(path).map_err(|e| e.to_string())?;
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(format!(
            "{} already exists.",
            path.file_name().unwrap_or_default().to_string_lossy()
        )),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// The modal, framed like the archive dialog. Escape and a click on the backdrop close it.
pub fn show(ctx: &egui::Context, p: &Palette, form: &mut FilesForm) -> Option<Outcome> {
    let mut outcome = None;
    let modal = theme::dialog(ctx, p, "files-dialog", 452.0, |ui| {
        outcome = form_ui(ui, p, form);
    });
    if modal.should_close() {
        outcome = Some(Outcome::Cancel);
    }
    outcome
}

fn form_ui(ui: &mut Ui, p: &Palette, form: &mut FilesForm) -> Option<Outcome> {
    ui.spacing_mut().item_spacing = egui::vec2(8.0, 16.0);
    ui.label(RichText::new("Files").font(theme::bold(17.5)).color(p.text));
    let mut outcome = None;
    // The name field stands above the list: the keyboard covers the bottom of the window.
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        if theme::success_button(ui, "Create").clicked() {
            outcome = Some(Outcome::Create);
        }
        let input = theme::text_input(ui, p, &mut form.name, "File name", 10, p.focus);
        // The hint is only a placeholder to a screen reader; the label names the field.
        input.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, "", &form.name, "File name");
            info.label = Some("File name".to_owned());
            info
        });
        // Enter ends the edit and drops focus; give it back for the next try.
        if input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            outcome = Some(Outcome::Create);
            input.request_focus();
        }
    });
    if let Some(error) = &form.error {
        ui.label(RichText::new(error).color(p.due));
    }
    if form.rows.is_empty() {
        ui.label(RichText::new("No files yet.").color(p.muted));
    }
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        for name in &form.rows {
            let width = ui.available_width();
            let button = egui::Button::new(name)
                .truncate()
                .min_size(egui::vec2(width, 32.0));
            if ui.add(button).clicked() {
                outcome = Some(Outcome::Open(name.clone()));
            }
        }
    });
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        if theme::secondary_button(ui, "Done").clicked() {
            outcome = Some(Outcome::Cancel);
        }
    });
    outcome
}

#[cfg(test)]
#[path = "tests/files_form_tests.rs"]
mod form_tests;
