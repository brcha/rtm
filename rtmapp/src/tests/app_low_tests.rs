//! The app in a window too low for the tab strip, as a phone's in landscape with its keyboard
//! open.

use super::support_tests::*;
use super::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

const LOW: egui::Vec2 = egui::vec2(800.0, 200.0);

/// Tall enough for the tabs: a phone's content in landscape without the keyboard.
const TALL: egui::Vec2 = egui::vec2(800.0, 330.0);

fn app_in(dir: &Path, size: egui::Vec2) -> Harness<'static, App> {
    harness_in(dir, "Alpha\n", closed_url(), size, |_| {})
}

#[test]
fn a_low_window_collapses_the_tabs_into_the_title() {
    let dir = temp_dir("ui-low-collapsed");
    let mut harness = app_in(&dir, LOW);

    assert!(harness.query_by_role(Role::Tab).is_none());
    harness.get_by_role_and_label(Role::Label, "todo.txt");
    assert!(harness.query_by_label("Rusty Todo.txt Manager").is_none());
    // The width alone decides about the sidebar.
    harness.get_by_label("Hide sidebar");

    open_chooser(&mut harness);
    assert!(harness.state().chooser);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_taller_window_brings_the_tabs_back() {
    let dir = temp_dir("ui-low-grown");
    let mut harness = app_in(&dir, LOW);

    harness.set_size(TALL);
    harness.run();

    harness.get_by_role_and_label(Role::Tab, "todo.txt");
    assert!(harness.query_by_label_contains("Open files:").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// Opening the chooser closes a phone's keyboard, which makes the window taller.
#[test]
fn the_chooser_stays_open_when_the_window_grows() {
    let dir = temp_dir("ui-low-chooser-grown");
    let mut harness = app_in(&dir, LOW);
    open_chooser(&mut harness);

    harness.set_size(TALL);
    harness.run();
    assert!(harness.state().chooser);

    harness.get_by_role_and_label(Role::Button, "Done").click();
    harness.run();
    assert!(!harness.state().chooser);
    harness.get_by_role_and_label(Role::Tab, "todo.txt");
    let _ = std::fs::remove_dir_all(dir);
}

/// The rename field opens a phone's keyboard, which makes the window low.
#[test]
fn a_tab_rename_keeps_the_strip_when_the_window_gets_low() {
    let dir = temp_dir("ui-low-rename");
    let mut harness = app_in(&dir, TALL);
    harness
        .get_by_role_and_label(Role::Tab, "todo.txt")
        .click_secondary();
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "Rename tab")
        .click();
    harness.run();

    harness.set_size(LOW);
    harness.run();
    assert!(harness.state().renaming.is_some());
    assert!(harness.query_by_label_contains("Open files:").is_none());

    harness.key_press(egui::Key::Enter);
    harness.run();
    assert!(harness.state().renaming.is_none());
    harness.get_by_label_contains("Open files:");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_add_row_of_a_phone_stays_above_a_landscape_keyboard() {
    let dir = temp_dir("ui-low-add-row");
    // What a phone's landscape keyboard leaves of the window.
    let size = egui::vec2(800.0, 114.0);
    let mut harness = app_in(&dir, size);
    harness.state_mut().mobile = true;
    harness.run();

    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
    let field = harness.get_by_role(Role::TextInput).rect();
    assert!(window.contains_rect(field), "{field:?}");
    let add = harness.get_by_role_and_label(Role::Button, "Add").rect();
    assert!(window.contains_rect(add), "{add:?}");
    let _ = std::fs::remove_dir_all(dir);
}
