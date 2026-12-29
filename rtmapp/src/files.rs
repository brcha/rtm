//! The Files dialog of a platform without file dialogs: it lists the todo files on this phone and
//! those of each repository's clone, opens one, creates one by name, closes the tab of an open one
//! and removes one on this phone that is not open. Also the rules for the names of the files.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Align, Key, Label, Layout, RichText, Ui};
use todotxt::TodoLibrary;

use crate::theme::{self, Palette};

/// What the dialog asks for. `repo` names the repository whose section asks, and is `None` for the
/// files on this phone.
pub enum Outcome {
    /// Open the file of this name.
    Open {
        repo: Option<String>,
        name: String,
    },
    /// Create the file of the name typed in a field.
    Create {
        repo: Option<String>,
        typed: String,
    },
    /// Close the tab at this path; the file stays.
    CloseTab(PathBuf),
    /// Ask before removing the file of this name.
    AskRemove(String),
    /// Remove the file the question names.
    Remove,
    /// Drop the question about a removal.
    CancelRemove,
    Cancel,
}

/// A file of the list.
pub struct Row {
    pub name: String,
    /// The path of its tab, when the file is open.
    pub tab: Option<PathBuf>,
}

/// The file a removal is being confirmed for.
pub struct Removal {
    pub name: String,
    /// The name of its archive, when the archive exists.
    pub archive: Option<String>,
}

/// The files of one repository's clone.
pub struct Section {
    pub name: String,
    pub url: String,
    /// `None` when the clone's directory is missing.
    pub rows: Option<Vec<Row>>,
}

/// The dialog's state: the files as last listed, the names typed so far, the line that says why its
/// last action failed and the removal being confirmed.
#[derive(Default)]
pub struct FilesForm {
    /// The files on this phone.
    pub rows: Vec<Row>,
    pub sections: Vec<Section>,
    pub name: String,
    /// The name typed in each repository's field, by the repository's name.
    pub names: HashMap<String, String>,
    pub error: Option<String>,
    pub removing: Option<Removal>,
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
        // Windows answers "access denied", not "exists", when the name is a directory.
        Err(e) if e.kind() == ErrorKind::AlreadyExists || path.exists() => Err(format!(
            "{} already exists.",
            path.file_name().unwrap_or_default().to_string_lossy()
        )),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// The path of the archive of the todo file `name` in `dir`, as `TodoLibrary::archive_path` names
/// it.
pub fn archive_of(dir: &Path, name: &str) -> PathBuf {
    TodoLibrary::new(dir.join(name).to_string_lossy().into_owned()).archive_path()
}

/// The modal, framed like the archive dialog. Escape and a click on the backdrop close it, or
/// drop the question about a removal. `closable` holds the paths of the tabs that can be closed
/// now.
pub fn show(
    ctx: &egui::Context,
    p: &Palette,
    form: &mut FilesForm,
    closable: &[PathBuf],
) -> Option<Outcome> {
    let mut outcome = None;
    let modal = theme::dialog(ctx, p, "files-dialog", 452.0, |ui| {
        outcome = form_ui(ui, p, form, closable);
    });
    if modal.should_close() {
        outcome = Some(if form.removing.is_some() {
            Outcome::CancelRemove
        } else {
            Outcome::Cancel
        });
    }
    outcome
}

/// The question about a removal, in place of the field and the list.
fn question_ui(ui: &mut Ui, p: &Palette, removal: &Removal) -> Option<Outcome> {
    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
    ui.label(
        RichText::new(format!("Remove {}?", removal.name))
            .font(theme::bold(17.5))
            .color(p.text),
    );
    let text = match &removal.archive {
        Some(archive) => format!(
            "The file and its archive, {archive}, are deleted from this device. This cannot be \
             undone."
        ),
        None => "The file is deleted from this device. This cannot be undone.".to_owned(),
    };
    ui.label(RichText::new(text).size(13.3).color(p.muted));
    ui.add_space(8.0);
    let mut outcome = None;
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        // The question shifts Remove under where the row's button was, so the second click of a
        // double-click on that button must not confirm.
        let remove = theme::danger_button(ui, "Remove");
        if remove.clicked() && !remove.double_clicked() {
            outcome = Some(Outcome::Remove);
        }
        if theme::secondary_button(ui, "Cancel").clicked() {
            outcome = Some(Outcome::CancelRemove);
        }
    });
    outcome
}

fn form_ui(
    ui: &mut Ui,
    p: &Palette,
    form: &mut FilesForm,
    closable: &[PathBuf],
) -> Option<Outcome> {
    if let Some(removal) = &form.removing {
        return question_ui(ui, p, removal);
    }
    ui.spacing_mut().item_spacing = egui::vec2(8.0, 16.0);
    ui.label(RichText::new("Files").font(theme::bold(17.5)).color(p.text));
    let mut outcome = None;
    if !form.sections.is_empty() {
        ui.label(heading(p, "On this phone"));
    }
    if name_field(ui, p, &mut form.name, "File name", "Create") {
        outcome = Some(Outcome::Create {
            repo: None,
            typed: form.name.clone(),
        });
    }
    if let Some(error) = &form.error {
        ui.label(RichText::new(error).color(p.due));
    }
    if form.rows.is_empty() {
        ui.label(RichText::new("No files yet.").color(p.muted));
    }
    outcome = rows_ui(ui, &form.rows, None, closable).or(outcome);
    for section in &form.sections {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add(Label::new(heading(p, &section.name)).truncate());
            let url = RichText::new(&section.url).size(13.3).color(p.muted);
            ui.add(Label::new(url).truncate());
        });
        let Some(rows) = &section.rows else {
            continue;
        };
        let repo = section.name.as_str();
        let typed = form.names.entry(section.name.clone()).or_default();
        let (field, button) = (format!("File name in {repo}"), format!("Create in {repo}"));
        // By the repository, not by position: the error line above comes and goes, and the field
        // keeps its focus.
        let stable = egui::UiBuilder::new().scope_id(egui::Id::unique(("files-repository", repo)));
        let asked = ui.scope_builder(stable, |ui| name_field(ui, p, typed, &field, &button));
        if asked.inner {
            outcome = Some(Outcome::Create {
                repo: Some(section.name.clone()),
                typed: typed.clone(),
            });
        }
        if rows.is_empty() {
            ui.label(RichText::new("No todo files yet.").color(p.muted));
        }
        outcome = rows_ui(ui, rows, Some(repo), closable).or(outcome);
    }
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        if theme::secondary_button(ui, "Done").clicked() {
            outcome = Some(Outcome::Cancel);
        }
    });
    outcome
}

/// The title of one place's files.
fn heading(p: &Palette, text: &str) -> RichText {
    RichText::new(text).font(theme::bold(14.0)).color(p.text)
}

/// A name field and its Create button, and whether a file was asked for. `field` and `button` name
/// the two to assistive technology.
fn name_field(ui: &mut Ui, p: &Palette, text: &mut String, field: &str, button: &str) -> bool {
    let mut asked = false;
    // The name field stands above the list: the keyboard covers the bottom of the window.
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        let create = theme::success_button(ui, "Create");
        create.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, button));
        asked = create.clicked();
        let input = theme::text_input(ui, p, text, "File name", 10, p.focus);
        // The hint is only a placeholder to a screen reader; the label names the field.
        input.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, "", text.as_str(), "File name");
            info.label = Some(field.to_owned());
            info
        });
        // Enter ends the edit and drops focus; give it back for the next try.
        if input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            asked = true;
            input.request_focus();
        }
    });
    asked
}

/// The files of one place, `repo` being the repository's name, each with its Close or Remove button.
fn rows_ui(ui: &mut Ui, rows: &[Row], repo: Option<&str>, closable: &[PathBuf]) -> Option<Outcome> {
    let mut outcome = None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        for row in rows {
            let size = egui::vec2(ui.available_width(), 32.0);
            ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                let action = match &row.tab {
                    Some(tab) => Some(("Close", closable.contains(tab))),
                    // A repository's file cannot be removed here.
                    None => repo.is_none().then_some(("Remove", true)),
                };
                if let Some((label, enabled)) = action {
                    let button = ui.add_enabled(enabled, egui::Button::new(label));
                    // The name tells the rows apart to a screen reader.
                    button.widget_info(|| {
                        let place = repo.map(|repo| format!(" in {repo}")).unwrap_or_default();
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            enabled,
                            format!("{label} {}{place}", row.name),
                        )
                    });
                    if button.clicked() {
                        outcome = Some(match &row.tab {
                            Some(tab) => Outcome::CloseTab(tab.clone()),
                            None => Outcome::AskRemove(row.name.clone()),
                        });
                    }
                }
                let name = egui::Button::new(&row.name)
                    .truncate()
                    .min_size(egui::vec2(ui.available_width(), 32.0));
                if ui.add(name).clicked() {
                    outcome = Some(Outcome::Open {
                        repo: repo.map(str::to_owned),
                        name: row.name.clone(),
                    });
                }
            });
        }
    });
    outcome
}

#[cfg(test)]
#[path = "tests/files_form_tests.rs"]
mod form_tests;
