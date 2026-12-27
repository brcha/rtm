//! The app on a platform without file dialogs, shortcuts and Quit (`App::mobile`), run on the
//! desktop build with the field switched on.

use super::support_tests::*;
use super::*;
use egui::Key;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn mobile_harness(dir: &Path, config: impl FnOnce(&mut AppConfig)) -> Harness<'static, App> {
    let mut harness = harness(dir, "Alpha\n", config);
    harness.state_mut().mobile = true;
    harness.run();
    harness
}

#[test]
fn the_menu_lists_files_archive_settings_and_about_only() {
    let dir = temp_dir("ui-mobile-menu");
    let mut harness = mobile_harness(&dir, |_| {});

    open_menu(&mut harness);
    for name in ["Files…", "Archive Done Items", "Settings…", "About"] {
        harness.get_by_role_and_label(Role::Button, name);
    }
    for name in ["New File", "Load File", "Quit"] {
        assert!(harness.query_by_label_contains(name).is_none(), "{name}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn with_no_file_the_page_has_a_files_button_and_the_tab_strip_a_plus() {
    let dir = temp_dir("ui-mobile-start");
    let mut harness = mobile_harness(&dir, |config| config.file_name = None);

    harness.get_by_label("No file loaded.");
    harness.get_by_role_and_label(Role::Button, "Files");
    for name in ["New File", "Load File"] {
        assert!(harness.query_by_label(name).is_none(), "{name}");
    }
    harness.state_mut().open_file(&dir.join("todo.txt"));
    harness.run();
    harness.get_by_label("Total items: 1");
    harness.get_by_role_and_label(Role::Button, "Open a file");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_settings_shortcut_opens_nothing_and_no_entry_shows_a_shortcut() {
    let dir = temp_dir("ui-mobile-shortcut");
    let mut harness = mobile_harness(&dir, |_| {});

    harness.key_combination_modifiers(egui::Modifiers::COMMAND, &[Key::Comma]);
    harness.run();
    assert!(harness.state().settings.is_none());

    open_menu(&mut harness);
    // An entry's accessible name ends in its shortcut, so the exact name shows there is none.
    harness.get_by_role_and_label(Role::Button, "Settings…");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_date_field_asks_for_no_keyboard_on_a_phone_only() {
    for mobile in [true, false] {
        let dir = temp_dir(&format!("ui-mobile-date-{mobile}"));
        let mut harness = harness(&dir, "Alpha\n", |_| {});
        harness.state_mut().mobile = mobile;
        open_editor(harness.state_mut(), 0);
        harness.run();

        for (field, typed) in [
            ("Line", true),
            ("Due Date", !mobile),
            ("Threshold", !mobile),
        ] {
            harness
                .get_by_role_and_label(Role::TextInput, field)
                .focus();
            harness.run();
            let asked = harness.output().platform_output.ime.is_some();
            assert_eq!(asked, typed, "{field}, mobile {mobile}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
