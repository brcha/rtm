//! The list of open files that stands in for the tab strip of a window under 600 px.

use super::support_tests::{tab, *};
use super::*;
use egui::Key;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use rstest::rstest;

/// `todo.txt`, shown, and `work.txt` labelled "Work", in a narrow window with the chooser open.
fn chooser(dir: &Path) -> Harness<'static, App> {
    let mut harness = two_tabs_in(dir, NARROW, false);
    open_chooser(&mut harness);
    harness
}

fn button<'h>(harness: &'h Harness<'_, App>, name: &'h str) -> egui_kittest::Node<'h> {
    harness.get_by_role_and_label(Role::Button, name)
}

/// Whether the title bar names `name`: the title is a label, a row's name a button.
fn titled(harness: &Harness<'_, App>, name: &str) -> bool {
    harness.query_by_role_and_label(Role::Label, name).is_some()
}

fn name_field<'h>(harness: &'h Harness<'_, App>, name: &'h str) -> egui_kittest::Node<'h> {
    harness.get(by().role(Role::TextInput).value(name))
}

/// A click in the corner of the window, on the backdrop of any dialog.
fn click_backdrop(harness: &mut Harness<'_, App>) {
    let pos = egui::pos2(4.0, 4.0);
    harness.hover_at(pos);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    harness.run();
}

fn shown_name<'h>(harness: &'h Harness<'_, App>) -> &'h str {
    &harness.state().file().unwrap().name
}

/// The `name` of the config's entry for `todo.txt`.
fn saved_todo_name(dir: &Path) -> Option<String> {
    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    let todo = (config.files.iter())
        .find(|entry| entry.path.ends_with("todo.txt"))
        .unwrap();
    todo.name.clone()
}

#[test]
fn the_window_width_picks_tabs_or_the_count_button() {
    let dir = temp_dir("ui-chooser-layouts");
    let mut harness = two_tabs(&dir, false);
    tab(&harness, "Work");
    assert!(harness.query_by_label_contains("Open files:").is_none());

    harness.set_size(NARROW);
    harness.run();
    assert_eq!(harness.query_all_by_role(Role::Tab).count(), 0);
    open_chooser(&mut harness);
    button(&harness, "Work");

    harness.set_size(WIDE);
    harness.run();
    assert!(!harness.state().chooser);
    tab(&harness, "Work");
    assert!(harness.query_by_label_contains("Open files:").is_none());

    harness.set_size(NARROW);
    harness.run();
    assert!(!harness.state().chooser);
    button(&harness, "Open files: 2");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_add_row_keeps_the_focus_across_the_limit() {
    let dir = temp_dir("ui-chooser-focus");
    let mut harness = two_tabs(&dir, false);
    harness.get_by_role(Role::TextInput).focus();
    harness.run();

    for size in [NARROW, WIDE] {
        harness.set_size(size);
        harness.run();
        assert!(
            harness.get_by_role(Role::TextInput).is_focused(),
            "{size:?}"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_count_and_the_title_follow_the_open_and_the_shown_file() {
    let dir = temp_dir("ui-chooser-count");
    let mut harness = two_tabs_in(&dir, NARROW, true);
    button(&harness, "Open files: 2");
    assert!(titled(&harness, "Work"));

    let work = harness.state().file().unwrap().path.clone();
    harness.state_mut().close(&work);
    harness.run();
    button(&harness, "Open files: 1");
    assert!(titled(&harness, "todo.txt"));

    let todo = harness.state().file().unwrap().path.clone();
    harness.state_mut().close(&todo);
    harness.run();
    button(&harness, "Open files: 0");
    assert!(!titled(&harness, "todo.txt"));

    harness.set_size(WIDE);
    harness.run();
    harness.get_by_label("Rusty Todo.txt Manager");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_click_on_a_row_shows_the_file_and_closes_the_chooser() {
    let dir = temp_dir("ui-chooser-switch");
    let mut harness = chooser(&dir);

    button(&harness, "Work").click();
    harness.run();

    assert!(!harness.state().chooser);
    assert_eq!(rows(&harness), ["Report"]);
    assert!(titled(&harness, "Work"));
    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert!(config.file_name.unwrap().ends_with("work.txt"));
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
fn the_close_question_takes_the_choosers_place_and_gives_it_back(
    #[values("Cancel", "Escape", "backdrop")] way: &str,
) {
    let dir = temp_dir("ui-chooser-close");
    let mut harness = chooser(&dir);

    close_row(&mut harness, "Work");
    harness.get_by_label("Close Work?");
    assert!(harness.query_by_label("Open files").is_none());
    match way {
        "Cancel" => {
            button(&harness, "Cancel").click();
            harness.run();
        }
        "Escape" => {
            harness.key_press(Key::Escape);
            harness.run();
        }
        _ => click_backdrop(&mut harness),
    }
    assert!(harness.query_by_label("Close Work?").is_none());
    harness.get_by_label("Open files");
    button(&harness, "Work");
    button(&harness, "todo.txt");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn confirming_the_close_question_gives_the_chooser_back_without_the_tab() {
    let dir = temp_dir("ui-chooser-close-tab");
    let mut harness = chooser(&dir);

    close_row(&mut harness, "Work");
    button(&harness, "Close tab").click();
    harness.run();
    harness.get_by_label("Open files");
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Work")
            .is_none()
    );
    button(&harness, "todo.txt");
    button(&harness, "Open files: 1");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_cross_waits_while_the_file_cannot_be_closed() {
    let dir = temp_dir("ui-chooser-close-wait");
    let mut harness = chooser(&dir);

    harness.state_mut().files[1].checking = true;
    harness.run_steps(3);
    assert!(
        button(&harness, "Close Work")
            .accesskit_node()
            .is_disabled()
    );
    let other = button(&harness, "Close todo.txt");
    assert!(!other.accesskit_node().is_disabled());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn rename_tab_edits_the_name_in_the_row() {
    let dir = temp_dir("ui-chooser-rename");
    let mut harness = chooser(&dir);

    pick_from_row_menu(&mut harness, "todo.txt", "Rename tab");
    assert!(name_field(&harness, "todo.txt").is_focused());
    name_field(&harness, "todo.txt").type_text("Personal");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();

    button(&harness, "Personal");
    assert!(titled(&harness, "Personal"));
    assert_eq!(saved_todo_name(&dir).as_deref(), Some("Personal"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn escape_cancels_the_rename_and_leaves_the_chooser_open() {
    let dir = temp_dir("ui-chooser-rename-escape");
    let mut harness = chooser(&dir);

    pick_from_row_menu(&mut harness, "todo.txt", "Rename tab");
    name_field(&harness, "todo.txt").type_text("Personal");
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();

    assert!(harness.state().chooser);
    assert!(harness.state().renaming.is_none());
    button(&harness, "todo.txt");
    assert_eq!(saved_todo_name(&dir), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_click_on_the_backdrop_keeps_the_new_name_and_closes_the_chooser() {
    let dir = temp_dir("ui-chooser-rename-backdrop");
    let mut harness = chooser(&dir);

    pick_from_row_menu(&mut harness, "todo.txt", "Rename tab");
    name_field(&harness, "todo.txt").type_text("Personal");
    harness.run();
    click_backdrop(&mut harness);

    assert!(!harness.state().chooser);
    assert_eq!(shown_name(&harness), "Personal");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_rename_follows_a_widened_window_and_is_dropped_by_a_narrowed_one() {
    let dir = temp_dir("ui-chooser-rename-resize");
    let mut harness = chooser(&dir);
    pick_from_row_menu(&mut harness, "todo.txt", "Rename tab");

    harness.set_size(WIDE);
    harness.run();
    assert!(name_field(&harness, "todo.txt").is_focused());

    harness.set_size(NARROW);
    harness.run();
    assert!(harness.state().renaming.is_none());
    assert_eq!(saved_todo_name(&dir), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn archive_settings_replace_the_chooser_with_the_dialog_of_that_file() {
    let dir = temp_dir("ui-chooser-archive");
    let mut harness = chooser(&dir);

    pick_from_row_menu(&mut harness, "Work", "Archive Settings…");

    assert!(!harness.state().chooser);
    let form = harness.state().archive_settings.as_ref().unwrap();
    assert!(form.path.ends_with("work.txt"));
    let _ = std::fs::remove_dir_all(dir);
}

// A click on either would start a real file dialog, so only their state is checked.
#[test]
fn new_file_and_load_file_wait_while_a_file_dialog_is_open() {
    let dir = temp_dir("ui-chooser-dialog-open");
    let mut harness = chooser(&dir);
    for name in ["New File…", "Load File…"] {
        assert!(!button(&harness, name).accesskit_node().is_disabled());
    }

    let (_send, receive) = mpsc::channel();
    harness.state_mut().dialog = Some((receive, App::open_file));
    harness.run_steps(3);

    for name in ["New File…", "Load File…"] {
        assert!(button(&harness, name).accesskit_node().is_disabled());
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn where_mobile_is_on_one_files_button_opens_the_files_dialog() {
    let dir = temp_dir("ui-chooser-mobile");
    let mut harness = two_tabs_in(&dir, NARROW, false);
    harness.state_mut().mobile = true;
    open_chooser(&mut harness);
    for name in ["New File…", "Load File…"] {
        assert!(harness.query_by_label(name).is_none(), "{name}");
    }

    button(&harness, "Files…").click();
    harness.run();

    assert!(!harness.state().chooser);
    harness.get_by_role_and_label(Role::TextInput, "File name");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn escape_and_done_close_the_chooser() {
    let dir = temp_dir("ui-chooser-dismiss");
    let mut harness = chooser(&dir);

    // Escape closes a row's menu first.
    button(&harness, "Tab menu of Work").click();
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.query_by_label("Rename tab").is_none());
    assert!(harness.state().chooser);

    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state().chooser);

    open_chooser(&mut harness);
    button(&harness, "Done").click();
    harness.run();
    assert!(!harness.state().chooser);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn with_no_file_the_chooser_has_no_rows_and_still_offers_new_files() {
    let dir = temp_dir("ui-chooser-empty");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |config| {
        config.file_name = None;
    });

    open_chooser(&mut harness);

    assert!(harness.query_by_label_contains("Tab menu of").is_none());
    button(&harness, "New File…");
    button(&harness, "Load File…");
    let _ = std::fs::remove_dir_all(dir);
}
