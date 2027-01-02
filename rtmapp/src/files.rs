//! The Files dialog of a platform without file dialogs: it lists the todo files on this phone and
//! those of each repository's clone, opens one, creates one by name, closes the tab of an open one
//! and removes one that is not open. It holds the form that sets a repository up and
//! the questions before a file or a repository is removed, and shows what a repository signs in
//! with. Also the rules for the names of the files.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Align, Key, Label, Layout, RichText, Ui};
use rtmsync::{CredentialKind, HostKey, Identity};
use todotxt::TodoLibrary;

use crate::access;
use crate::creds::Secret;
use crate::repos::{self, SetupForm};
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
    AskRemove {
        repo: Option<String>,
        name: String,
    },
    /// Ask before removing the repository of this name.
    AskRemoveRepository(String),
    /// Remove what the question names.
    Remove,
    /// Drop the question about a removal.
    CancelRemove,
    /// Show the setup form.
    AddRepository,
    /// Show the setup form for the listed repository of this name.
    SetUpAgain(String),
    /// Clone what the setup form names.
    Clone,
    /// Drop the setup form.
    CancelSetup,
    /// Show what the repository of this name signs in with.
    Access(String),
    /// Go back from it to the list.
    CloseAccess,
    /// Accept the host key the dialog asks about.
    TrustHost,
    /// Save the token typed under "Access…".
    SaveToken,
    /// Remove the saved token of the repository under "Access…".
    RemoveToken,
    Cancel,
}

/// What the app holds of a repository's setup.
pub struct Setup<'a> {
    /// The form, shown in place of the list.
    pub form: Option<&'a mut SetupForm>,
    /// The default identity of the commits; `None` until it has been read.
    pub default: Option<Option<&'a Identity>>,
    /// The app keeps the default identity.
    pub own_identity: bool,
    /// The app signs in to remotes itself.
    pub signs_in: bool,
    /// The repository under "Access…" has a saved token.
    pub token_saved: bool,
    /// The app's SSH key, where it has one to show.
    pub key: Option<PublicKey>,
    /// The host key the dialog asks about, and whether another one is accepted for its host.
    pub host: Option<(HostKey, bool)>,
}

/// The app's SSH key as a form shows it.
pub enum PublicKey {
    Making,
    /// The line a Git host takes.
    Ready(String),
}

/// A file of the list.
pub struct Row {
    pub name: String,
    /// The path of its tab, when the file is open.
    pub tab: Option<PathBuf>,
}

/// What a removal is being confirmed for.
pub enum Removal {
    File {
        /// The repository it is in; `None` for a file on this phone.
        repo: Option<String>,
        name: String,
        /// The name of its archive, when the archive exists.
        archive: Option<String>,
    },
    Repository {
        name: String,
        url: String,
        /// Whether the clone holds commits that were never pushed, or why that could not be told;
        /// `None` while it is checked.
        unpushed: Option<Result<bool, String>>,
    },
}

/// The files of one repository's clone.
pub struct Section {
    pub name: String,
    pub url: String,
    /// `None` when the clone's directory is missing.
    pub rows: Option<Vec<Row>>,
    /// A removal of one of its files is under way.
    pub removing: bool,
    /// The app signs in to it, so it has "Access…".
    pub access: bool,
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
    /// The repository whose sign-in is shown in place of the list.
    pub access: Option<String>,
    /// The user name and the token typed there.
    pub user: String,
    pub token: Secret,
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

/// Deletes the file `name` in `dir` and its archive, the archive first, so a failure between the
/// two never leaves an archive nobody can reach. Both paths are built from the directory and the
/// names, never from a resolved path: a row replaced by a link since the list was read must not lead
/// out of the directory.
pub fn delete(dir: &Path, name: &str) -> Result<(), String> {
    let (path, archive) = (dir.join(name), archive_of(dir, name));
    match std::fs::remove_file(&archive) {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            return Err(format!("{}: {e}", archive.display()));
        }
        _ => {}
    }
    std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The path of the archive of the todo file `name` in `dir`, as `TodoLibrary::archive_path` names
/// it.
pub fn archive_of(dir: &Path, name: &str) -> PathBuf {
    TodoLibrary::new(dir.join(name).to_string_lossy().into_owned()).archive_path()
}

/// The modal, framed like the archive dialog. Escape and a click on the backdrop close it, or
/// drop the question about a removal or a setup form that is not cloning. `closable` holds the
/// paths of the tabs that can be closed now, `removable` the names of the repositories that can be
/// removed now.
pub fn show(
    ctx: &egui::Context,
    p: &Palette,
    form: &mut FilesForm,
    closable: &[PathBuf],
    removable: &[String],
    setup: Setup,
) -> Option<Outcome> {
    let mut outcome = None;
    let cancellable = setup.form.as_ref().is_some_and(|form| !form.cloning);
    let modal = theme::dialog(ctx, p, "files-dialog", 452.0, |ui| {
        outcome = form_ui(ui, p, form, closable, removable, setup);
    });
    if modal.should_close() {
        outcome = Some(if form.removing.is_some() {
            Outcome::CancelRemove
        } else if cancellable {
            Outcome::CancelSetup
        } else if form.access.is_some() {
            Outcome::CloseAccess
        } else {
            Outcome::Cancel
        });
    }
    outcome
}

/// The question about a removal, in place of the list.
fn question_ui(ui: &mut Ui, p: &Palette, removal: &Removal) -> Option<Outcome> {
    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
    let title = match removal {
        Removal::File {
            repo: Some(repo),
            name,
            ..
        } => format!("Remove {name} from {repo}?"),
        Removal::File { name, .. } | Removal::Repository { name, .. } => format!("Remove {name}?"),
    };
    ui.label(RichText::new(title).font(theme::bold(17.5)).color(p.text));
    let muted = |text: &str| RichText::new(text).size(13.3).color(p.muted);
    // A removal of a repository waits for the check of what would be lost with it.
    let mut checked = true;
    match removal {
        Removal::File { repo, archive, .. } => {
            let (files, are, their) = match archive {
                Some(archive) => (
                    format!("The file and its archive, {archive},"),
                    "are",
                    "their",
                ),
                None => ("The file".to_owned(), "is", "its"),
            };
            let text = match repo {
                Some(_) => format!(
                    "{files} {are} deleted from this device and, with the next sync, from the \
                     repository and from every device that syncs with it. The repository keeps \
                     {their} history."
                ),
                None => format!("{files} {are} deleted from this device. This cannot be undone."),
            };
            ui.label(muted(&text));
        }
        Removal::Repository { url, unpushed, .. } => {
            ui.label(muted(url));
            ui.label(muted(
                "The clone is deleted from this device. The remote repository is not touched.",
            ));
            let warning = match unpushed {
                None => {
                    checked = false;
                    ui.label(muted("Checking…"));
                    None
                }
                Some(Ok(false)) => None,
                Some(Ok(true)) => Some(
                    "It holds commits that were never pushed. They are lost with it.".to_owned(),
                ),
                Some(Err(e)) => Some(format!(
                    "It could not be checked for commits that were never pushed: {e}"
                )),
            };
            if let Some(warning) = warning {
                ui.label(RichText::new(warning).size(13.3).color(p.due));
            }
        }
    }
    ui.add_space(8.0);
    let mut outcome = None;
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        // The question shifts Remove under where the row's button was, so the second click of a
        // double-click on that button must not confirm.
        let remove = ui
            .add_enabled_ui(checked, |ui| theme::danger_button(ui, "Remove"))
            .inner;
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
    removable: &[String],
    setup: Setup,
) -> Option<Outcome> {
    if let Some(removal) = &form.removing {
        return question_ui(ui, p, removal);
    }
    ui.spacing_mut().item_spacing = egui::vec2(8.0, 16.0);
    let mut setup = setup;
    if let Some(form) = setup.form.take() {
        return setup_ui(ui, p, form, &setup);
    }
    let shown = (form.sections.iter()).find(|section| Some(&section.name) == form.access.as_ref());
    if let Some(section) = shown {
        let (user, token) = (&mut form.user, &mut form.token);
        let error = form.error.as_deref();
        return access_ui(ui, p, section, error, &setup, user, token);
    }
    // A setup offers the default identity, so it waits for it to be read.
    let can_set_up = setup.default.is_some();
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
    outcome = rows_ui(ui, &form.rows, None, closable, true).or(outcome);
    for section in &form.sections {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add(Label::new(heading(p, &section.name)).truncate());
            let url = RichText::new(&section.url).size(13.3).color(p.muted);
            ui.add(Label::new(url).truncate());
        });
        match &section.rows {
            None => {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(RichText::new("Not on this phone").color(p.muted));
                    let name = format!("Set up {} again", section.name);
                    if section_button(ui, "Set up again", &name, can_set_up) {
                        outcome = Some(Outcome::SetUpAgain(section.name.clone()));
                    }
                });
            }
            Some(rows) => {
                let repo = section.name.as_str();
                let typed = form.names.entry(section.name.clone()).or_default();
                let (field, button) = (format!("File name in {repo}"), format!("Create in {repo}"));
                // By the repository, not by position: the error line above comes and goes, and the
                // field keeps its focus.
                let stable =
                    egui::UiBuilder::new().scope_id(egui::Id::unique(("files-repository", repo)));
                let asked =
                    ui.scope_builder(stable, |ui| name_field(ui, p, typed, &field, &button));
                if asked.inner {
                    outcome = Some(Outcome::Create {
                        repo: Some(section.name.clone()),
                        typed: typed.clone(),
                    });
                }
                if rows.is_empty() {
                    ui.label(RichText::new("No todo files yet.").color(p.muted));
                }
                let removable = !section.removing;
                outcome = rows_ui(ui, rows, Some(repo), closable, removable).or(outcome);
            }
        }
        if section.access {
            let name = format!("Access to {}", section.name);
            if section_button(ui, "Access…", &name, true) {
                outcome = Some(Outcome::Access(section.name.clone()));
            }
        }
        let name = format!("Remove repository {}", section.name);
        if section_button(
            ui,
            "Remove repository",
            &name,
            removable.contains(&section.name),
        ) {
            outcome = Some(Outcome::AskRemoveRepository(section.name.clone()));
        }
    }
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        if theme::secondary_button(ui, "Done").clicked() {
            outcome = Some(Outcome::Cancel);
        }
        let add = ui.add_enabled_ui(can_set_up, |ui| {
            theme::secondary_button(ui, "Add repository…")
        });
        if add.inner.clicked() {
            outcome = Some(Outcome::AddRepository);
        }
    });
    outcome
}

/// The form that sets a repository up, in place of the list.
fn setup_ui(ui: &mut Ui, p: &Palette, form: &mut SetupForm, setup: &Setup) -> Option<Outcome> {
    // The identity its commits carry unless another one is typed.
    let default = setup.default.flatten();
    let own_identity = setup.own_identity;
    let title = if form.again {
        "Set up repository again"
    } else {
        "Add repository"
    };
    ui.label(RichText::new(title).font(theme::bold(17.5)).color(p.text));
    ui.add_enabled_ui(!form.cloning, |ui| {
        let example = "https://example.com/you/todo.git";
        let address = theme::titled_input(ui, p, "Repository address", &mut form.address, example);
        if address.changed() {
            // The question was about the address that is gone.
            form.host_key = None;
            if !form.name_edited {
                form.name = repos::name_from(&form.address);
            }
        }
        let name = ui.add_enabled_ui(!form.again, |ui| {
            theme::titled_input(ui, p, "Repository name", &mut form.name, "")
        });
        form.name_edited |= name.inner.changed();
        if setup.signs_in && access::kind_of(form.address.trim()) == Some(CredentialKind::Token) {
            theme::titled_input(ui, p, "User name (optional)", &mut form.user, "");
            theme::titled_secret(ui, p, "Token (optional)", &mut form.token.0);
            let hint = "A public repository needs none.";
            ui.label(RichText::new(hint).size(12.6).color(p.muted));
        }
        if let Some(default) = default {
            let mut commit_as = !form.other_identity;
            let text = format!("Commit as {} <{}>", default.name, default.email);
            ui.checkbox(&mut commit_as, text);
            form.other_identity = !commit_as;
        }
        if default.is_none() || form.other_identity {
            theme::titled_input(ui, p, "Commit name", &mut form.identity_name, "");
            theme::titled_input(ui, p, "Commit email", &mut form.identity_email, "");
            if default.is_none() && own_identity {
                let hint = "These are used for every repository that names no other identity. You \
                            can change them in Settings.";
                ui.label(RichText::new(hint).size(12.6).color(p.muted));
            }
        }
    });
    let ssh = access::kind_of(form.address.trim()) == Some(CredentialKind::SshKey);
    if let Some(key) = setup.key.as_ref().filter(|_| ssh) {
        key_ui(ui, p, key);
    }
    let mut outcome = None;
    if let Some((host, changed)) = &setup.host
        && host_ui(ui, p, host, *changed, "Trust and clone")
    {
        outcome = Some(Outcome::TrustHost);
    }
    if let Some(error) = &form.error {
        ui.label(RichText::new(error).color(p.due));
    }
    // The row first: a centred layout directly in the dialog takes all the height that is left.
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if form.cloning {
                // The clone goes on without the dialog.
                if theme::secondary_button(ui, "Done").clicked() {
                    outcome = Some(Outcome::Cancel);
                }
                ui.label(RichText::new("Cloning…").color(p.muted));
                theme::spinner(ui, 20.0, p.muted, "Cloning");
            } else {
                if theme::success_button(ui, "Clone").clicked() {
                    outcome = Some(Outcome::Clone);
                }
                if theme::secondary_button(ui, "Cancel").clicked() {
                    outcome = Some(Outcome::CancelSetup);
                }
            }
        });
    });
    outcome
}

/// What the repository of `section` signs in with, in place of the list.
fn access_ui(
    ui: &mut Ui,
    p: &Palette,
    section: &Section,
    error: Option<&str>,
    setup: &Setup,
    user: &mut String,
    token: &mut Secret,
) -> Option<Outcome> {
    let title = format!("Access to {}", section.name);
    ui.add(Label::new(RichText::new(title).font(theme::bold(17.5)).color(p.text)).truncate());
    let url = RichText::new(&section.url).size(13.3).color(p.muted);
    ui.add(Label::new(url).truncate());
    let mut outcome = None;
    if access::kind_of(&section.url) == Some(CredentialKind::Token) {
        outcome = token_ui(ui, p, setup.token_saved, user, token);
    } else {
        if let Some(key) = &setup.key {
            key_ui(ui, p, key);
        }
        if let Some((host, changed)) = &setup.host
            && host_ui(ui, p, host, *changed, "Trust this key")
        {
            outcome = Some(Outcome::TrustHost);
        }
    }
    if let Some(error) = error {
        ui.label(RichText::new(error).color(p.due));
    }
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        if theme::secondary_button(ui, "Back").clicked() {
            outcome = Some(Outcome::CloseAccess);
        }
    });
    outcome
}

/// The token of an `https://` repository, under "Access…".
fn token_ui(
    ui: &mut Ui,
    p: &Palette,
    saved: bool,
    user: &mut String,
    token: &mut Secret,
) -> Option<Outcome> {
    let state = if saved {
        "A token is saved."
    } else {
        "No token is saved."
    };
    ui.label(RichText::new(state).color(p.text));
    theme::titled_input(ui, p, "User name (optional)", user, "");
    theme::titled_secret(ui, p, "Token", &mut token.0);
    let mut outcome = None;
    ui.horizontal_wrapped(|ui| {
        if theme::success_button(ui, "Save").clicked() {
            outcome = Some(Outcome::SaveToken);
        }
        if saved && theme::danger_button(ui, "Remove token").clicked() {
            outcome = Some(Outcome::RemoveToken);
        }
    });
    outcome
}

/// The app's public key, read-only, with the button that copies it.
fn key_ui(ui: &mut Ui, p: &Palette, key: &PublicKey) {
    let muted = |text: &str| RichText::new(text).size(12.6).color(p.muted);
    let PublicKey::Ready(line) = key else {
        ui.horizontal(|ui| {
            theme::spinner(ui, 20.0, p.muted, "Making the key");
            ui.label(muted("Making the key…"));
        });
        return;
    };
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let title = "App's public key";
        ui.label(RichText::new(title).size(12.6).color(p.text));
        // A `&str` takes no edits.
        let mut shown = line.as_str();
        let field = egui::TextEdit::multiline(&mut shown)
            .desired_rows(3)
            .desired_width(f32::INFINITY);
        let field = ui.add(field);
        theme::field_menu(ui, &field);
        field.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, "", line.as_str(), "");
            info.label = Some(title.to_owned());
            info
        });
        ui.label(muted("Add it to the Git host with write access."));
        if theme::secondary_button(ui, "Copy key").clicked() {
            ui.ctx().copy_text(line.clone());
        }
    });
}

/// The question about a host key the app does not trust, and whether it was accepted.
fn host_ui(ui: &mut Ui, p: &Palette, key: &HostKey, changed: bool, trust: &str) -> bool {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        if changed {
            let warning = format!(
                "The host key of {} has changed. Someone may be between this phone and the \
                 server. Check the new fingerprint before you trust it.",
                key.host
            );
            ui.label(RichText::new(warning).color(p.due));
        } else {
            let text = format!(
                "The host key of {} is not trusted yet. Its fingerprint:",
                key.host
            );
            ui.label(RichText::new(text).color(p.text));
        }
        ui.label(RichText::new(&key.fingerprint).monospace().color(p.text));
        let button = if changed {
            theme::danger_button(ui, "Trust the new key")
        } else {
            theme::success_button(ui, trust)
        };
        button.clicked()
    })
    .inner
}

/// A button of a repository's section, and whether it was clicked. `name` tells the sections apart
/// to assistive technology.
fn section_button(ui: &mut Ui, label: &str, name: &str, enabled: bool) -> bool {
    let button = ui
        .add_enabled_ui(enabled, |ui| theme::secondary_button(ui, label))
        .inner;
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    button.clicked()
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
/// `removable` says whether a Remove can be asked for now.
fn rows_ui(
    ui: &mut Ui,
    rows: &[Row],
    repo: Option<&str>,
    closable: &[PathBuf],
    removable: bool,
) -> Option<Outcome> {
    let mut outcome = None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        for row in rows {
            let size = egui::vec2(ui.available_width(), 32.0);
            ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                let (label, enabled) = match &row.tab {
                    Some(tab) => ("Close", closable.contains(tab)),
                    None => ("Remove", removable),
                };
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
                        None => Outcome::AskRemove {
                            repo: repo.map(str::to_owned),
                            name: row.name.clone(),
                        },
                    });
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
