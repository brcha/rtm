//! The Files dialog, run on the desktop build with `App::mobile` switched on and the files in
//! `files` beside the test's config.

use super::support_tests::*;
use super::*;
use egui::Key;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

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
fn listed(app: &App) -> Vec<&str> {
    (app.file_list.as_ref().unwrap().rows.iter())
        .map(|row| row.name.as_str())
        .collect()
}

/// The button of the row `name`: "Close" or "Remove". The tab of an open file has a Close button
/// of the same name, drawn before the dialog.
fn row_button<'h>(
    harness: &'h Harness<'_, App>,
    action: &str,
    name: &str,
) -> egui_kittest::Node<'h> {
    let label = format!("{action} {name}");
    let named = label.clone();
    harness
        .get_all_by(move |node| {
            node.role() == Role::Button && node.label().is_some_and(|l| l == named)
        })
        .last()
        .unwrap_or_else(|| panic!("{label}"))
}

fn click_at(harness: &Harness<'_, App>, pos: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
    }
}

/// Opens `name` from the dialog, and the dialog again.
fn open_listed_file(harness: &mut Harness<'_, App>, name: &str) {
    harness.get_by_role_and_label(Role::Button, name).click();
    harness.run();
    open_dialog(harness);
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

#[test]
fn the_row_of_an_open_file_closes_its_tab_and_keeps_the_file() {
    let dir = temp_dir("ui-files-close-row");
    let mut harness = files_harness(&dir, &["work.txt"]);

    open_dialog(&mut harness);
    open_listed_file(&mut harness, "work.txt");
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Remove work.txt")
            .is_none()
    );
    row_button(&harness, "Close", "work.txt").click();
    harness.run();

    // No question: the tab is closed at once and the dialog stays.
    assert!(harness.state().file_list.is_some());
    assert_eq!(harness.state().files.len(), 1);
    assert!(dir.join("files").join("work.txt").exists());
    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert!(
        config
            .files
            .iter()
            .all(|entry| !entry.path.ends_with("work.txt"))
    );
    harness.get_by_role_and_label(Role::Button, "Remove work.txt");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn close_waits_while_the_tab_cannot_be_closed() {
    let dir = temp_dir("ui-files-close-wait");
    let mut harness = files_harness(&dir, &["work.txt"]);
    open_dialog(&mut harness);
    open_listed_file(&mut harness, "work.txt");

    let app = harness.state_mut();
    app.files
        .iter_mut()
        .find(|file| file.name == "work.txt")
        .unwrap()
        .checking = true;
    harness.run_steps(3);
    assert!(
        row_button(&harness, "Close", "work.txt")
            .accesskit_node()
            .is_disabled()
    );

    let app = harness.state_mut();
    app.files.iter_mut().for_each(|file| file.checking = false);
    harness.run_steps(3);
    assert!(
        !row_button(&harness, "Close", "work.txt")
            .accesskit_node()
            .is_disabled()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn remove_asks_and_names_the_archive_only_when_there_is_one() {
    let dir = temp_dir("ui-files-remove-ask");
    let mut harness = files_harness(&dir, &["todo.txt", "work.txt", "work.done.txt"]);

    open_dialog(&mut harness);
    row_button(&harness, "Remove", "work.txt").click();
    harness.run();
    harness.get_by_label("Remove work.txt?");
    harness.get_by_label(
        "The file and its archive, work.done.txt, are deleted from this device. This cannot be \
         undone.",
    );
    harness
        .get_by_role_and_label(Role::Button, "Cancel")
        .click();
    harness.run();
    harness.get_by_role_and_label(Role::TextInput, "File name");

    row_button(&harness, "Remove", "todo.txt").click();
    harness.run();
    harness.get_by_label("Remove todo.txt?");
    harness.get_by_label("The file is deleted from this device. This cannot be undone.");

    // Escape drops the question, not the dialog.
    harness.key_press(Key::Escape);
    harness.run();
    harness.get_by_role_and_label(Role::TextInput, "File name");
    assert!(
        harness
            .state()
            .file_list
            .as_ref()
            .unwrap()
            .removing
            .is_none()
    );
    for name in ["todo.txt", "work.txt", "work.done.txt"] {
        assert!(dir.join("files").join(name).exists(), "{name}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_confirmed_remove_deletes_the_file_and_its_archive() {
    let dir = temp_dir("ui-files-remove");
    let mut harness = files_harness(&dir, &["todo.txt", "work.txt", "work.done.txt"]);
    open_dialog(&mut harness);

    for name in ["work.txt", "todo.txt"] {
        row_button(&harness, "Remove", name).click();
        harness.run();
        harness
            .get_by_role_and_label(Role::Button, "Remove")
            .click();
        harness.run();
        assert!(!dir.join("files").join(name).exists(), "{name}");
    }
    assert!(!dir.join("files").join("work.done.txt").exists());
    harness.get_by_label("No files yet.");
    assert!(harness.state().file_list.as_ref().unwrap().error.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn remove_leaves_both_files_while_another_program_holds_the_lock() {
    let dir = temp_dir("ui-files-remove-locked");
    let mut harness = files_harness(&dir, &["work.txt", "work.done.txt"]);
    open_dialog(&mut harness);
    let path = dir.join("files").join("work.txt");
    let held = todotxt::WriteLock::acquire(&rtmsync::lock_target(&path)).unwrap();

    row_button(&harness, "Remove", "work.txt").click();
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "Remove")
        .click();
    harness.run();

    harness.get_by_label("work.txt is in use by another rtm program.");
    assert!(path.exists());
    assert!(dir.join("files").join("work.done.txt").exists());
    drop(held);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_opened_since_the_question_is_not_removed() {
    let dir = temp_dir("ui-files-remove-open");
    let mut harness = files_harness(&dir, &["work.txt"]);
    open_dialog(&mut harness);
    row_button(&harness, "Remove", "work.txt").click();
    harness.run();

    harness
        .state_mut()
        .open_file(&dir.join("files").join("work.txt"));
    harness
        .get_by_role_and_label(Role::Button, "Remove")
        .click();
    harness.run();

    harness.get_by_label("work.txt is open; close its tab first.");
    assert!(dir.join("files").join("work.txt").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_second_click_of_a_double_click_on_remove_does_not_confirm() {
    let dir = temp_dir("ui-files-remove-double");
    // Frames 20 ms apart, so two clicks a few frames apart are a double-click.
    let mut harness = support_tests::harness_stepping(
        &dir,
        "Alpha\n",
        closed_url(),
        support_tests::WIDE,
        0.02,
        |_| {},
    );
    harness.state_mut().mobile = true;
    write_file(&dir, "work.txt", "");
    harness.run();
    open_dialog(&mut harness);

    // A window height at which the question's Remove lies under the row's: the question is
    // centred in the window, so the two meet at some height.
    let mut point = None;
    for height in (300..=700).step_by(4) {
        harness.set_size(egui::vec2(900.0, height as f32));
        harness.run_steps(3);
        let row = row_button(&harness, "Remove", "work.txt").rect();
        row_button(&harness, "Remove", "work.txt").click();
        harness.run();
        let confirm = harness.get_by_role_and_label(Role::Button, "Remove").rect();
        harness
            .get_by_role_and_label(Role::Button, "Cancel")
            .click();
        harness.run();
        let both = row.intersect(confirm);
        if both.is_positive() {
            point = Some(both.center());
            break;
        }
    }
    let point = point.expect("no window height puts the two buttons over each other");

    // The click on Cancel above and the first click here would make a triple-click.
    for _ in 0..20 {
        harness.step();
    }
    click_at(&harness, point);
    harness.step();
    harness.step();
    click_at(&harness, point);
    harness.step();
    harness.run();

    harness.get_by_label("Remove work.txt?");
    assert!(dir.join("files").join("work.txt").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_gone_since_the_question_shows_an_error_and_a_missing_archive_is_no_error() {
    let dir = temp_dir("ui-files-remove-gone");
    let mut harness = files_harness(&dir, &["work.txt"]);
    open_dialog(&mut harness);

    // No archive: removing the file alone works.
    row_button(&harness, "Remove", "work.txt").click();
    harness.run();
    std::fs::remove_file(dir.join("files").join("work.txt")).unwrap();
    harness
        .get_by_role_and_label(Role::Button, "Remove")
        .click();
    harness.run();

    let error = harness.state().file_list.as_ref().unwrap().error.clone();
    assert!(error.is_some_and(|e| e.contains("work.txt")));
    let _ = std::fs::remove_dir_all(dir);
}
