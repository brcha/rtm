//! The Files dialog, run on the desktop build with `App::mobile` switched on and the files in
//! `files` beside the test's config.

use super::support_tests::*;
use super::*;
use egui::Key;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

/// The app with `Alpha` open, `names` written in `files`, and `mobile` on.
fn files_harness(dir: &Path, names: &[&str]) -> Harness<'static, App> {
    let mut harness = harness(dir, "Alpha\n", |_| {});
    harness.state_mut().mobile = true;
    for name in names {
        write_file(dir, name, "");
    }
    harness.run();
    harness
}

fn write_file(dir: &Path, name: &str, contents: &str) {
    std::fs::create_dir_all(dir.join("files")).unwrap();
    std::fs::write(dir.join("files").join(name), contents).unwrap();
}

fn open_dialog(harness: &mut Harness<'_, App>) {
    open_menu(harness);
    entry(harness, "Files…").click();
    harness.run();
    harness.get_by_role_and_label(Role::TextInput, "File name");
}

fn type_name(harness: &mut Harness<'_, App>, name: &str) {
    let input = harness.get_by_role_and_label(Role::TextInput, "File name");
    input.focus();
    input.type_text(name);
    harness.run();
}

fn create(harness: &mut Harness<'_, App>, name: &str) {
    type_name(harness, name);
    harness
        .get_by_role_and_label(Role::Button, "Create")
        .click();
    harness.run();
}

/// The names of the rows of the dialog, in order.
fn listed(app: &App) -> Vec<String> {
    app.file_list.as_ref().unwrap().rows.clone()
}

#[test]
fn the_menu_the_plus_and_the_start_page_each_open_the_dialog() {
    let dir = temp_dir("ui-files-ways");
    let mut harness = files_harness(&dir, &[]);

    open_dialog(&mut harness);
    harness.get_by_role_and_label(Role::Button, "Done").click();
    harness.run();
    assert!(harness.state().file_list.is_none());

    harness
        .get_by_role_and_label(Role::Button, "Open a file")
        .click();
    harness.run();
    harness.get_by_role_and_label(Role::TextInput, "File name");
    harness.get_by_role_and_label(Role::Button, "Done").click();
    harness.run();

    let mut start = support_tests::harness(&dir, "Alpha\n", |config| config.file_name = None);
    start.state_mut().mobile = true;
    start.run();
    start.get_by_role_and_label(Role::Button, "Files").click();
    start.run();
    start.get_by_role_and_label(Role::TextInput, "File name");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_list_shows_the_todo_files_in_order_and_no_archive() {
    let dir = temp_dir("ui-files-list");
    let mut harness = files_harness(&dir, &["work.txt", "todo.txt", "done.txt", "notes.md"]);

    open_dialog(&mut harness);
    assert_eq!(listed(harness.state()), ["todo.txt", "work.txt"]);
    for name in ["todo.txt", "work.txt"] {
        harness.get_by_role_and_label(Role::Button, name);
    }
    assert!(harness.query_by_label("done.txt").is_none());
    assert!(harness.query_by_label("No files yet.").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_empty_or_missing_directory_shows_no_files_yet() {
    let dir = temp_dir("ui-files-empty");
    let mut harness = files_harness(&dir, &[]);

    // `files` does not exist yet, and opening the dialog does not create it.
    open_dialog(&mut harness);
    harness.get_by_label("No files yet.");
    assert!(!dir.join("files").exists());
    harness.get_by_role_and_label(Role::Button, "Done").click();
    harness.run();

    std::fs::create_dir(dir.join("files")).unwrap();
    open_dialog(&mut harness);
    harness.get_by_label("No files yet.");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_click_on_a_name_opens_the_file_and_closes_the_dialog() {
    let dir = temp_dir("ui-files-open");
    let mut harness = files_harness(&dir, &[]);
    write_file(&dir, "work.txt", "Report\n");

    open_dialog(&mut harness);
    harness
        .get_by_role_and_label(Role::Button, "work.txt")
        .click();
    harness.run();

    assert!(harness.state().file_list.is_none());
    harness.get_by_label("Total items: 1");
    harness.get_by_role_and_label(Role::Label, "Report");
    let path = dir.join("files").join("work.txt").canonicalize().unwrap();
    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert!(
        config
            .files
            .iter()
            .any(|entry| Path::new(&entry.path) == path)
    );
    assert_eq!(harness.state().files.len(), 2);

    // A file that is open shows its tab and gets no second one.
    support_tests::tab(&harness, "todo.txt").click();
    harness.run();
    harness.get_by_role_and_label(Role::Label, "Alpha");
    write_file(&dir, "todo.txt", "Alpha\n");
    open_dialog(&mut harness);
    harness
        .get_by_role_and_label(Role::Button, "work.txt")
        .click();
    harness.run();
    harness.get_by_role_and_label(Role::Label, "Report");
    assert_eq!(harness.state().files.len(), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_name_with_create_or_enter_makes_an_empty_file_in_a_new_directory_and_opens_it() {
    let dir = temp_dir("ui-files-create");
    let mut harness = files_harness(&dir, &[]);

    open_dialog(&mut harness);
    create(&mut harness, "work");
    let path = dir.join("files").join("work.txt");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
    assert!(harness.state().file_list.is_none());
    support_tests::tab(&harness, "work.txt");
    assert_eq!(harness.state().active, Some(path.canonicalize().unwrap()));

    open_dialog(&mut harness);
    type_name(&mut harness, "home");
    harness.key_press(Key::Enter);
    harness.run();
    assert!(dir.join("files").join("home.txt").exists());
    support_tests::tab(&harness, "home.txt");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_name_that_cannot_be_created_is_refused_in_the_dialog_and_nothing_is_written() {
    let dir = temp_dir("ui-files-refused");
    let mut harness = files_harness(&dir, &["todo.txt"]);
    write_file(&dir, "todo.txt", "Keep\n");
    std::fs::create_dir(dir.join("files").join("dir.txt")).unwrap();

    open_dialog(&mut harness);
    for (typed, message) in [
        ("", "Enter a name for the file."),
        ("a/b", "A file name cannot contain / or \\."),
        (".hidden", "A file name cannot start with a dot."),
        (
            "done",
            "done.txt and names ending in .done.txt are kept for archives.",
        ),
        ("todo", "todo.txt already exists."),
        ("dir", "dir.txt already exists."),
    ] {
        harness.state_mut().file_list.as_mut().unwrap().name.clear();
        harness.run();
        create(&mut harness, typed);
        harness.get_by_label(message);
        assert!(harness.state().file_list.is_some(), "{typed:?}");
        assert_eq!(harness.state().files.len(), 1, "{typed:?}");
    }
    assert_eq!(
        std::fs::read_to_string(dir.join("files").join("todo.txt")).unwrap(),
        "Keep\n"
    );
    let mut names: Vec<_> = std::fs::read_dir(dir.join("files"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["dir.txt", "todo.txt"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_that_cannot_be_opened_shows_its_error_in_the_dialog() {
    let dir = temp_dir("ui-files-gone");
    let mut harness = files_harness(&dir, &["work.txt"]);

    open_dialog(&mut harness);
    std::fs::remove_file(dir.join("files").join("work.txt")).unwrap();
    harness
        .get_by_role_and_label(Role::Button, "work.txt")
        .click();
    harness.run();

    assert!(harness.state().file_list.is_some());
    assert!(harness.state().error.is_none());
    assert!(harness.query_by_label("work.txt").is_none());
    harness.get_by_label("No files yet.");
    harness.get_by_label_contains("work.txt");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_page_of_a_file_that_failed_to_load_names_files() {
    let dir = temp_dir("ui-files-texts");
    let mut harness = files_harness(&dir, &[]);
    let missing = dir.join("files").join("missing.txt");
    let app = harness.state_mut();
    app.config.add_file(&missing.to_string_lossy());
    app.files = open_session(&mut app.config).0;
    app.active = Some(missing);
    harness.run();

    harness.get_by_label(
        "No file loaded. Open Files in the menu at the left of the title bar to create or open a \
         file.",
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn where_mobile_is_off_the_menu_has_no_files() {
    let dir = temp_dir("ui-files-desktop");
    let mut harness = harness(&dir, "Alpha\n", |_| {});

    open_menu(&mut harness);
    entry(&harness, "New File…");
    assert!(harness.query_by_label_contains("Files…").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_close_question_names_files_where_mobile_is_on() {
    let dir = temp_dir("ui-files-close");
    let mut harness = files_harness(&dir, &[]);

    harness.state_mut().confirm_close = harness.state().active.clone();
    harness.run();
    harness.get_by_label_contains("Files opens it again.");
    let _ = std::fs::remove_dir_all(dir);
}
