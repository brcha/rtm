//! The app driven headless through its AccessKit tree with egui_kittest: real clicks and typing,
//! then the todo.txt and config on disk are checked.

use egui::{Key, Modifiers, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};

use super::support_tests::tab;
use super::support_tests::*;
use super::*;
use crate::fixtures::each_way_to_close;
use rstest::rstest;
use rstest_reuse::apply;

fn today() -> String {
    chrono::Local::now()
        .date_naive()
        .format("%Y-%m-%d")
        .to_string()
}

#[test]
fn the_configured_file_opens_at_startup() {
    let dir = temp_dir("ui-startup");
    let harness = harness(&dir, "First item\nSecond item\n", |_| {});

    assert_eq!(rows(&harness), ["First item", "Second item"]);
    harness.get_by_label("Total items: 2");
    assert!(harness.query_by_label_contains("No file loaded").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_row_shows_its_line_as_written() {
    let dir = temp_dir("ui-row-as-written");
    let line = "(B) Prepare presentation on +Horizon and @DDI-O for @SerbianWeekly due:2026-02-01";
    let harness = harness(&dir, &format!("{line}\n"), |_| {});

    harness.get_by_role_and_label(Role::Label, line);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_config_from_before_the_file_list_is_migrated_on_the_next_save_only() {
    let dir = temp_dir("ui-old-config");
    let mut harness = harness(&dir, "First item\n", |config| {
        config.vcs = Some("git".into());
    });
    let before = std::fs::read(dir.join("config.toml")).unwrap();
    harness.run();

    assert_eq!(rows(&harness), ["First item"]);
    assert_eq!(std::fs::read(dir.join("config.toml")).unwrap(), before);
    let text = String::from_utf8(before).unwrap();
    assert!(
        text.contains("vcs = \"git\"") && !text.contains("[[files]]"),
        "{text}"
    );

    harness
        .get_by_role_and_label(Role::CheckBox, "Reverse sort order")
        .click();
    harness.run();

    let text = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    let table: toml::Table = text.parse().unwrap();
    let file = resolve(&dir.join("todo.txt")).unwrap();
    assert_eq!(table["file_name"].as_str(), file.to_str());
    assert!(!table.contains_key("vcs"), "{text}");
    let Some([entry]) = table
        .get("files")
        .and_then(|files| files.as_array())
        .map(Vec::as_slice)
    else {
        panic!("one entry: {text}");
    };
    assert_eq!(entry.get("path").and_then(|v| v.as_str()), file.to_str());
    assert_eq!(entry.get("vcs").and_then(|v| v.as_str()), Some("git"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_choice_of_a_file_named_through_a_detour_is_found_after_startup() {
    let dir = temp_dir("ui-detour");
    let harness = harness(&dir, "First item\n", |config| {
        let detour = dir.join("sub").join("..").join("todo.txt");
        config.file_name = Some(detour.to_string_lossy().into_owned());
        config.vcs = Some("pijul".into());
    });

    let app = harness.state();
    let file = app
        .file()
        .unwrap()
        .library
        .as_ref()
        .unwrap()
        .file_name
        .clone();
    assert_eq!(Path::new(&file), resolve(&dir.join("todo.txt")).unwrap());
    assert_eq!(app.config.file_name.as_deref(), Some(file.as_str()));
    assert_eq!(app.config.files.len(), 1);
    assert_eq!(
        sync::chosen(&app.config, Path::new(&file)),
        Some(rtmsync::Vcs::Pijul)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_app_line_and_the_file_line_are_both_shown() {
    let dir = temp_dir("ui-errors");
    let mut harness = harness(&dir, "First item\n", |_| {});

    harness.state_mut().error = Some("Could not save the config: test".to_owned());
    harness.state_mut().file_mut().unwrap().error = Some("Not committed: test".to_owned());
    harness.run();

    let app_line = harness
        .get_by_label("Could not save the config: test")
        .rect();
    let file_line = harness.get_by_label("Not committed: test").rect();
    assert!(
        app_line.bottom() <= file_line.top(),
        "{app_line:?} {file_line:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_chosen_in_the_dialog_opens_and_is_saved_in_the_config() {
    let dir = temp_dir("ui-open");
    let mut harness = harness(&dir, "", |config| config.file_name = None);
    assert_eq!(start_buttons(&harness), 2);

    let chosen = dir.join("sub").join("chosen.txt");
    std::fs::write(&chosen, "From the dialog\n").unwrap();
    // Clicking Load File would start a real file dialog; its result is handed over instead.
    dialog_returned(harness.state_mut(), Some(chosen.clone()), App::open_file);
    harness.run();

    assert_eq!(rows(&harness), ["From the dialog"]);
    assert_eq!(start_buttons(&harness), 0);
    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    let canonical = resolve(&chosen).unwrap();
    assert_eq!(config.file_name.as_deref(), canonical.to_str());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn adding_through_enter_and_the_add_button_saves_the_items() {
    let dir = temp_dir("ui-add");
    let mut harness = harness(&dir, "First\n", |_| {});

    let input = harness.get_by_role(Role::TextInput);
    input.focus();
    input.type_text("Second +Proj");
    harness.key_press(Key::Enter);
    harness.run();
    harness.get_by_role(Role::TextInput).type_text("Third");
    harness.get_by_label("Add").click();
    harness.run();

    let today = today();
    assert_eq!(
        file_lines(&dir),
        [
            "First".to_owned(),
            format!("{today} Second +Proj"),
            format!("{today} Third"),
        ]
    );
    assert_eq!(
        harness.get_by_role(Role::TextInput).value().as_deref(),
        Some("")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_row_checkbox_completes_and_uncompletes() {
    let dir = temp_dir("ui-toggle");
    let mut harness = harness(&dir, "Pay bill\n", |config| {
        config.show_completed_items = true;
    });

    harness
        .get_by_role_and_label(Role::CheckBox, "Pay bill")
        .click();
    harness.run();

    assert_eq!(file_lines(&dir), [format!("x {} Pay bill", today())]);
    let checkbox = harness.get_by_role_and_label(Role::CheckBox, "Pay bill");
    assert_eq!(
        checkbox.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );

    checkbox.click();
    harness.run();

    assert_eq!(file_lines(&dir), ["Pay bill"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn editing_in_the_dialog_saves_the_fields() {
    let dir = temp_dir("ui-edit");
    let mut harness = harness(&dir, "Old text\nOther\n", |_| {});

    harness
        .get_by_role_and_label(Role::Label, "Old text")
        .click();
    harness.run();
    harness.get_by_label("Edit Item");
    let line = harness.get_by_label("Line");
    line.focus();
    harness.key_combination_modifiers(egui::Modifiers::COMMAND, &[Key::A]);
    line.type_text("New text");
    harness.get_by_label("Due Date").focus();
    harness.get_by_label("Due Date").type_text("2026-11-05");
    harness.run();
    // The Due Date field opened its calendar, and a click on Save would only close it.
    harness.key_press(Key::Escape);
    harness.run();
    harness.get_by_label("Save").click();
    harness.run();

    assert_eq!(file_lines(&dir), ["New text due:2026-11-05", "Other"]);
    assert!(harness.query_by_label("Edit Item").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// The value of the edit dialog's field labelled `label`.
fn field_value(harness: &Harness<'_, App>, label: &str) -> String {
    harness.get_by_label(label).value().unwrap_or_default()
}

/// Selects all of the edit dialog's field labelled `label` and types `text` over it.
fn retype(harness: &mut Harness<'_, App>, label: &str, text: &str) {
    let field = harness.get_by_label(label);
    field.focus();
    harness.key_combination_modifiers(egui::Modifiers::COMMAND, &[Key::A]);
    harness.key_press(Key::Backspace);
    harness.get_by_label(label).type_text(text);
}

#[test]
fn tags_typed_in_the_line_show_in_the_fields_and_are_saved_in_place() {
    let dir = temp_dir("ui-edit-line");
    let mut harness = harness(&dir, "Prepare presentation\n", |_| {});
    let typed = "(A) Prepare presentation on +Horizon and @DDI-O for @SerbianWeekly due:2026-12-01";

    edit_row(&mut harness, "Prepare presentation");
    retype(&mut harness, "Line", typed);
    harness.run();
    assert_eq!(
        field_value(&harness, "Projects (comma separated)"),
        "Horizon"
    );
    assert_eq!(
        field_value(&harness, "Contexts (comma separated)"),
        "DDI-O, SerbianWeekly"
    );
    assert_eq!(field_value(&harness, "Due Date"), "2026-12-01");
    assert_eq!(field_value(&harness, "Priority"), "(A) High");

    // Enter in a field saves, with that field in the line.
    let projects = harness.get_by_label("Projects (comma separated)");
    projects.focus();
    harness.key_press(Key::End);
    harness
        .get_by_label("Projects (comma separated)")
        .type_text(", Talks");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(file_lines(&dir), [format!("{typed} +Talks")]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_priority_picked_by_keyboard_closes_the_list() {
    let dir = temp_dir("ui-edit-priority-keyboard");
    let mut harness = harness(&dir, "Alpha\n", |_| {});

    edit_row(&mut harness, "Alpha");
    harness.get_by_label("Priority").focus();
    harness.key_press(Key::Space);
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "(A) High")
        .focus();
    harness.key_press(Key::Space);
    harness.run();

    assert_eq!(field_value(&harness, "Priority"), "(A) High");
    let other = harness.query_by_role_and_label(Role::Button, "(B) Medium");
    assert!(other.is_none());
    assert!(harness.get_by_label("Priority").is_focused());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn field_changes_show_in_the_line() {
    let dir = temp_dir("ui-edit-fields");
    let mut harness = harness(&dir, "Prepare +Horizon slides for @work\n", |_| {});

    edit_row(&mut harness, "Prepare +Horizon slides for @work");
    retype(&mut harness, "Contexts (comma separated)", "work, phone");
    harness.run();
    assert_eq!(
        field_value(&harness, "Line"),
        "Prepare +Horizon slides for @work @phone"
    );
    retype(&mut harness, "Projects (comma separated)", "");
    harness.run();
    assert_eq!(
        field_value(&harness, "Line"),
        "Prepare slides for @work @phone"
    );
    harness.get_by_label("Save").click();
    harness.run();

    assert_eq!(file_lines(&dir), ["Prepare slides for @work @phone"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_done_item_opens_read_only() {
    let dir = temp_dir("ui-edit-done");
    let mut harness = harness(&dir, "x 2026-11-01 Paid rent +home\n", |config| {
        config.show_completed_items = true;
    });

    edit_row(&mut harness, "Paid rent +home");
    harness.get_by_label("Edit Item");
    assert!(harness.get_by_label("Line").accesskit_node().is_disabled());
    assert!(harness.query_by_label("Save").is_none());
    harness.get_by_label("Cancel");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn deleting_an_item_with_sub_items_asks_and_removes_them_all() {
    let dir = temp_dir("ui-delete");
    let uuid = "11111111-1111-1111-1111-111111111111";
    let contents =
        format!("Parent uuid:{uuid}\nChild one sub:{uuid}\nUnrelated\nChild two sub:{uuid}\n");
    let mut harness = harness(&dir, &contents, |_| {});

    harness.get_by_role_and_label(Role::Label, "Parent").click();
    harness.run();
    harness.get_by_label("Delete item").click();
    harness.run();
    harness.get_by_label("Delete this item and 2 sub-items?");

    // Keep goes back to the trash button and writes nothing.
    harness.get_by_label("Keep").click();
    harness.run();
    assert!(
        harness
            .query_by_label("Delete this item and 2 sub-items?")
            .is_none()
    );
    assert_eq!(file_lines(&dir).len(), 4);

    harness.get_by_label("Delete item").click();
    harness.run();
    harness.get_by_label("Delete").click();
    harness.run();

    assert_eq!(file_lines(&dir), ["Unrelated"]);
    assert!(harness.query_by_label("Edit Item").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_checkbox_of_a_parent_asks_before_completing_its_sub_items() {
    let dir = temp_dir("ui-complete-tree");
    let uuid = "11111111-1111-1111-1111-111111111111";
    let contents = format!("Parent uuid:{uuid}\nChild sub:{uuid}\n");
    let mut harness = harness(&dir, &contents, |_| {});
    let title = "Complete this item and its 1 open sub-item?";
    let tick = |harness: &mut Harness<'_, App>| {
        harness
            .get_by_role_and_label(Role::CheckBox, "Parent")
            .click();
        harness.run();
        harness.get_by_label(title);
    };

    tick(&mut harness);
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.query_by_label(title).is_none());
    assert_eq!(file_lines(&dir), contents.lines().collect::<Vec<_>>());

    tick(&mut harness);
    harness
        .get_by_role_and_label(Role::Button, "Complete")
        .click();
    harness.run();

    assert!(harness.query_by_label(title).is_none());
    let done = |line: &str| format!("x {} {line}", today());
    let expected: Vec<String> = contents.lines().map(done).collect();
    assert_eq!(file_lines(&dir), expected);
    let _ = std::fs::remove_dir_all(dir);
}

/// Two identical lines with another between them, so the file shows which of the two changed.
const TWICE: &str = "Call dentist\nOther\nCall dentist\n";

/// The second of the two `Call dentist` nodes with `role`: the file's third line.
fn second_call<'h>(harness: &'h Harness<'_, App>, role: Role) -> egui_kittest::Node<'h> {
    harness
        .get_all_by_role_and_label(role, "Call dentist")
        .nth(1)
        .unwrap()
}

#[test]
fn the_checkbox_of_the_second_identical_line_completes_that_line() {
    let dir = temp_dir("ui-twice-toggle");
    let mut harness = harness(&dir, TWICE, |_| {});

    second_call(&harness, Role::CheckBox).click();
    harness.run();

    let done = format!("x {} Call dentist", today());
    assert_eq!(file_lines(&dir), ["Call dentist", "Other", done.as_str()]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn saving_the_second_identical_line_edits_that_line() {
    let dir = temp_dir("ui-twice-edit");
    let mut harness = harness(&dir, TWICE, |_| {});

    second_call(&harness, Role::Label).click();
    harness.run();
    let line = harness.get_by_label("Line");
    line.focus();
    harness.key_combination_modifiers(egui::Modifiers::COMMAND, &[Key::A]);
    line.type_text("Call the dentist");
    harness.run();
    harness.get_by_label("Save").click();
    harness.run();

    assert_eq!(
        file_lines(&dir),
        ["Call dentist", "Other", "Call the dentist"]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn deleting_the_second_identical_line_removes_that_line() {
    let dir = temp_dir("ui-twice-delete");
    let mut harness = harness(&dir, TWICE, |_| {});

    second_call(&harness, Role::Label).click();
    harness.run();
    harness.get_by_label("Delete item").click();
    harness.run();
    harness.get_by_label("Delete").click();
    harness.run();

    assert_eq!(file_lines(&dir), ["Call dentist", "Other"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_filter_and_sort_toggles_change_the_list_and_are_saved() {
    let dir = temp_dir("ui-filters");
    let contents = "x 2026-01-01 Done item\nFuture item due:2099-01-01\nUndated item\n\
                    Late item due:2021-01-01\nEarly item due:2020-01-01\n";
    let mut harness = harness(&dir, contents, |_| {});
    assert_eq!(rows(&harness), ["Undated item", "Early item", "Late item"]);

    harness.get_by_label("Show completed items").click();
    harness.run();
    harness.get_by_label("Show future items").click();
    harness.run();
    assert_eq!(
        rows(&harness),
        [
            "Done item",
            "Undated item",
            "Early item",
            "Late item",
            "Future item"
        ]
    );

    harness.get_by_label("Hide items without due date").click();
    harness.run();
    assert_eq!(rows(&harness), ["Early item", "Late item", "Future item"]);

    harness.get_by_label("Reverse sort order").click();
    harness.run();
    assert_eq!(rows(&harness), ["Future item", "Late item", "Early item"]);

    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert!(config.show_completed_items && config.show_future_items);
    assert!(config.hide_no_date && config.reverse_sort);
    assert_eq!(
        std::fs::read_to_string(dir.join("todo.txt")).unwrap(),
        contents
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_config_that_does_not_parse_is_shown_and_never_saved() {
    let dir = temp_dir("ui-bad-config");
    let config_path = dir.join("config.toml");
    let text = "[[files]]\npath = \"/todo/home.txt\"\nname = \"Home\"\nthis is = = not toml\n";
    std::fs::write(&config_path, text).unwrap();
    let mut harness = Harness::builder()
        .with_size(WIDE)
        .with_max_steps(60)
        .build_eframe(|cc| {
            App::with_config(cc, config_path.clone(), closed_url(), LockDir::Shared, None)
        });
    harness.run();
    harness.get_by_label_contains("Could not read the config");

    harness.get_by_label("Show completed items").click();
    harness.run();
    assert_eq!(std::fs::read_to_string(&config_path).unwrap(), text);
    let _ = std::fs::remove_dir_all(dir);
}

// The menu and the Settings dialog.

/// How many of the New File and Load File buttons the page shows while no file is open.
fn start_buttons(harness: &Harness<'_, App>) -> usize {
    ["New File", "Load File"]
        .into_iter()
        .filter(|name| {
            harness
                .query_by_role_and_label(Role::Button, name)
                .is_some()
        })
        .count()
}

fn add_row_enabled(harness: &Harness<'_, App>) -> bool {
    let input = harness.get_by_role(Role::TextInput);
    let add = harness.get_by_role_and_label(Role::Button, "Add");
    let enabled = !input.accesskit_node().is_disabled();
    assert_eq!(enabled, !add.accesskit_node().is_disabled());
    enabled
}

#[test]
fn the_menu_has_the_file_entries_settings_about_and_quit() {
    let dir = temp_dir("ui-menu");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    // The sidebar no longer has the file buttons.
    assert!(harness.query_by_label("New File").is_none());
    assert!(harness.query_by_label("Load File").is_none());

    open_menu(&mut harness);
    for name in [
        "New File…",
        "Load File…",
        "Archive Done Items",
        "Settings…",
        "About",
        "Quit",
    ] {
        assert!(
            !self::entry(&harness, name).accesskit_node().is_disabled(),
            "{name}"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_file_entries_are_disabled_while_a_file_dialog_is_open() {
    let dir = temp_dir("ui-menu-dialog");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    // A dialog that has not returned yet.
    let (_send, receive) = mpsc::channel();
    harness.state_mut().dialog = Some((receive, App::open_file));
    open_menu(&mut harness);
    for name in ["New File…", "Load File…"] {
        assert!(
            self::entry(&harness, name).accesskit_node().is_disabled(),
            "{name}"
        );
    }
    assert!(!entry(&harness, "Settings…").accesskit_node().is_disabled());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn settings_saves_sync_and_the_interval() {
    let dir = temp_dir("ui-settings");
    let mut harness = harness(&dir, "Alpha\n", |config| config.sync = true);
    open_menu(&mut harness);
    entry(&harness, "Settings…").click();
    harness.run();

    let interval = harness.get_by_label("Sync every");
    interval.focus();
    harness.run();
    harness.key_combination_modifiers(Modifiers::COMMAND, &[Key::A]);
    harness.get_by_label("Sync every").type_text("25");
    harness.key_press(Key::Enter);
    harness.run();
    harness
        .get_by_role_and_label(Role::CheckBox, "Sync through the file's repository")
        .click();
    harness.run();
    harness.get_by_label("Save").click();
    harness.run();

    assert!(harness.query_by_label("Settings").is_none());
    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert!(!config.sync);
    assert_eq!(config.sync_interval_minutes, 25);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn archive_done_items_archives_the_shown_file() {
    let dir = temp_dir("ui-archive");
    let mut harness = harness(&dir, "Alpha\nx 2026-01-02 Pay rent\n", |_| {});
    open_menu(&mut harness);
    entry(&harness, "Archive Done Items").click();
    harness.run();
    assert_eq!(file_lines(&dir), ["Alpha"]);
    assert_eq!(
        std::fs::read_to_string(dir.join("done.txt")).unwrap(),
        "x 2026-01-02 Pay rent\n"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn archive_done_items_is_disabled_without_a_loaded_file() {
    let dir = temp_dir("ui-archive-none");
    let mut harness = harness(&dir, "Alpha\n", |config| config.file_name = None);
    harness.state_mut().files.clear();
    harness.state_mut().active = None;
    open_menu(&mut harness);
    assert!(
        entry(&harness, "Archive Done Items")
            .accesskit_node()
            .is_disabled()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn settings_saves_the_archive_settings() {
    let dir = temp_dir("ui-settings-archive");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    open_menu(&mut harness);
    entry(&harness, "Settings…").click();
    harness.run();

    let days = harness.get_by_label("Older than");
    days.focus();
    harness.run();
    harness.key_combination_modifiers(Modifiers::COMMAND, &[Key::A]);
    harness.get_by_label("Older than").type_text("7");
    harness.key_press(Key::Enter);
    harness.run();
    harness
        .get_by_role_and_label(Role::CheckBox, "Archive done items automatically")
        .click();
    harness.run();
    harness.get_by_label("Save").click();
    harness.run();

    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert!(config.auto_archive);
    assert_eq!(config.archive_older_than_days, 7);
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_way_to_close)]
fn cancel_and_escape_leave_the_config_alone(escape: bool) {
    let dir = temp_dir("ui-settings-cancel");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    let before = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    open_menu(&mut harness);
    entry(&harness, "Settings…").click();
    harness.run();
    harness
        .get_by_role_and_label(Role::CheckBox, "Sync through the file's repository")
        .click();
    harness.run();
    if escape {
        harness.key_press(Key::Escape);
    } else {
        harness.get_by_label("Cancel").click();
    }
    harness.run();
    assert!(harness.state().settings.is_none());
    assert_eq!(
        std::fs::read_to_string(dir.join("config.toml")).unwrap(),
        before
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_interval_above_the_field_range_survives_a_save() {
    let dir = temp_dir("ui-settings-long");
    let mut harness = harness(&dir, "Alpha\n", |config| {
        config.sync_interval_minutes = 2880;
    });
    open_menu(&mut harness);
    entry(&harness, "Settings…").click();
    harness.run();
    harness.get_by_label("Save").click();
    harness.run();
    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert_eq!(config.sync_interval_minutes, 2880);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_settings_shortcut_opens_settings_but_not_over_the_edit_dialog() {
    let dir = temp_dir("ui-settings-shortcut");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    harness.run();
    assert!(harness.state().settings.is_some());
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.state().settings.is_none());

    harness.state_mut().open_editor(0);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    harness.run();
    assert!(harness.state().settings.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_way_to_close)]
fn about_shows_the_version_and_the_links_and_closes(escape: bool) {
    let dir = temp_dir("ui-about");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    open_menu(&mut harness);
    entry(&harness, "About").click();
    harness.run();
    harness.get_by_label(&format!("Version {}", env!("CARGO_PKG_VERSION")));
    for link in ["Website", "Report a problem", "MIT licence"] {
        harness.get_by_role_and_label(Role::Link, link);
    }
    // The menu's shortcuts are inactive while it is open.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    harness.run();
    assert!(harness.state().settings.is_none());
    if escape {
        harness.key_press(Key::Escape);
    } else {
        harness.get_by_label("Close").click();
    }
    harness.run();
    assert!(!harness.state().about);
    assert!(harness.query_by_label("Website").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_menu_entry_picked_by_keyboard_closes_the_menu() {
    let dir = temp_dir("ui-menu-keyboard");
    let mut harness = harness(&dir, "Alpha\n", |_| {});

    harness.get_by_label("Menu").focus();
    harness.key_press(Key::Space);
    harness.run();
    entry(&harness, "Settings").focus();
    harness.key_press(Key::Space);
    harness.run();

    assert!(harness.state().settings.is_some());
    let quit = harness.query_by(|node| {
        node.role() == Role::Button && node.label().is_some_and(|label| label.starts_with("Quit"))
    });
    assert!(quit.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn quit_closes_the_window_through_the_normal_close() {
    let dir = temp_dir("ui-quit");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    open_menu(&mut harness);
    entry(&harness, "Quit").click();
    // The frame that handles the click sends the command.
    harness.step();
    let commands = &harness.output().viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(
        commands.contains(&egui::ViewportCommand::Close),
        "{commands:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Clicks the Theme radio `label` in the open Settings dialog.
fn pick_theme(harness: &mut Harness<'_, App>, label: &str) {
    harness
        .get_by_role_and_label(Role::RadioButton, label)
        .click();
    harness.run();
}

#[apply(each_way_to_close)]
fn the_theme_changes_on_click_and_cancel_reverts_it(escape: bool) {
    let dir = temp_dir("ui-theme-cancel");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    let saved = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    // Headless, Follow system is dark.
    assert_eq!(harness.ctx.theme(), egui::Theme::Dark);
    open_settings(&mut harness);
    pick_theme(&mut harness, "Light");
    assert_eq!(harness.ctx.theme(), egui::Theme::Light, "before Save");
    if escape {
        harness.key_press(Key::Escape);
    } else {
        harness.get_by_label("Cancel").click();
    }
    harness.run();
    assert!(harness.query_by_label("Settings").is_none());
    assert_eq!(harness.ctx.theme(), egui::Theme::Dark, "escape: {escape}");
    assert_eq!(
        std::fs::read_to_string(dir.join("config.toml")).unwrap(),
        saved
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn saving_the_theme_writes_it_and_keeps_it() {
    let dir = temp_dir("ui-theme-save");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    open_settings(&mut harness);
    pick_theme(&mut harness, "Light");
    harness.get_by_label("Save").click();
    harness.run();
    assert!(harness.query_by_label("Settings").is_none());
    assert_eq!(harness.ctx.theme(), egui::Theme::Light);
    assert_eq!(
        AppConfig::load(&dir.join("config.toml")).unwrap().theme,
        "light"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_saved_theme_is_used_at_start_and_dark_can_be_picked() {
    let dir = temp_dir("ui-theme-start");
    let mut harness = harness(&dir, "Alpha\n", |config| config.theme = "light".to_owned());
    assert_eq!(harness.ctx.theme(), egui::Theme::Light);
    open_settings(&mut harness);
    pick_theme(&mut harness, "Dark");
    harness.get_by_label("Save").click();
    harness.run();
    assert_eq!(harness.ctx.theme(), egui::Theme::Dark);
    assert_eq!(
        AppConfig::load(&dir.join("config.toml")).unwrap().theme,
        "dark"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn follow_system_tracks_the_system_theme() {
    let dir = temp_dir("ui-theme-system");
    let mut harness = harness(&dir, "Alpha\n", |config| config.theme = "light".to_owned());
    harness.input_mut().system_theme = Some(egui::Theme::Dark);
    harness.run();
    assert_eq!(
        harness.ctx.theme(),
        egui::Theme::Light,
        "a fixed theme stays"
    );
    open_settings(&mut harness);
    pick_theme(&mut harness, "Follow system");
    harness.get_by_label("Save").click();
    harness.run();
    assert_eq!(harness.ctx.theme(), egui::Theme::Dark);
    assert_eq!(
        AppConfig::load(&dir.join("config.toml")).unwrap().theme,
        "system"
    );
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        harness.input_mut().system_theme = Some(theme);
        harness.run();
        assert_eq!(harness.ctx.theme(), theme);
    }
    let _ = std::fs::remove_dir_all(dir);
}

// Tabs.

/// Clicks the close button of the tab `name`, then answers the question with `answer`.
fn close_tab(harness: &mut Harness<'_, App>, name: &str, answer: &str) {
    let close = format!("Close {name}");
    harness.get_by_role_and_label(Role::Button, &close).click();
    harness.run();
    harness.get_by_label(&format!("Close {name}?"));
    harness.get_by_role_and_label(Role::Button, answer).click();
    harness.run();
}

#[test]
fn every_saved_file_has_a_tab_and_the_saved_one_is_shown() {
    let dir = temp_dir("ui-tabs-startup");
    let harness = two_tabs(&dir, true);

    assert!(
        !tab(&harness, "todo.txt")
            .accesskit_node()
            .is_selected()
            .unwrap_or(false)
    );
    assert_eq!(
        tab(&harness, "Work").accesskit_node().is_selected(),
        Some(true)
    );
    assert_eq!(rows(&harness), ["Report"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn clicking_a_tab_shows_its_file_and_quick_add_goes_there() {
    let dir = temp_dir("ui-tabs-switch");
    let mut harness = two_tabs(&dir, false);
    assert_eq!(rows(&harness), ["Alpha"]);

    tab(&harness, "Work").click();
    harness.run();
    assert_eq!(rows(&harness), ["Report"]);
    let input = harness.get_by_role(Role::TextInput);
    input.focus();
    input.type_text("Send invoice");
    harness.key_press(Key::Enter);
    harness.run();

    let work = std::fs::read_to_string(dir.join("work.txt")).unwrap();
    assert!(work.contains("Send invoice"), "{work}");
    assert_eq!(file_lines(&dir), ["Alpha"]);
    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    let canonical = resolve(&dir.join("work.txt")).unwrap();
    assert_eq!(config.file_name.as_deref(), canonical.to_str());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn closing_a_tab_removes_it_and_its_entry() {
    let dir = temp_dir("ui-tabs-close");
    let mut harness = two_tabs(&dir, true);

    close_tab(&mut harness, "Work", "Cancel");
    tab(&harness, "Work");
    close_tab(&mut harness, "Work", "Close tab");

    assert!(harness.query_by_role_and_label(Role::Tab, "Work").is_none());
    assert_eq!(rows(&harness), ["Alpha"]);
    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    let [entry] = config.files.as_slice() else {
        panic!("one entry: {:?}", config.files);
    };
    assert!(entry.path.ends_with("todo.txt"), "{entry:?}");
    assert_eq!(config.file_name.as_ref(), Some(&entry.path));

    close_tab(&mut harness, "todo.txt", "Close tab");
    assert_eq!(start_buttons(&harness), 2);
    assert_eq!(AppConfig::load(&dir.join("config.toml")).unwrap().files, []);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_add_button_offers_new_file_and_load_file() {
    let dir = temp_dir("ui-tabs-add");
    let mut harness = harness(&dir, "Alpha\n", |_| {});

    harness.get_by_label("Open a file").click();
    harness.run();

    for name in ["New File…", "Load File…"] {
        assert!(
            !self::entry(&harness, name).accesskit_node().is_disabled(),
            "{name}"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

// The page while no file is open.

#[test]
fn with_no_file_open_the_page_offers_new_file_and_load_file() {
    let dir = temp_dir("ui-start");
    let mut harness = harness(&dir, "", |config| config.file_name = None);

    assert!(harness.query_by_role(Role::Tab).is_none());
    for name in ["New File", "Load File"] {
        let button = harness.get_by_role_and_label(Role::Button, name);
        assert!(!button.accesskit_node().is_disabled(), "{name}");
    }
    assert!(!add_row_enabled(&harness));

    // A dialog that has not returned yet.
    let (_send, receive) = mpsc::channel();
    harness.state_mut().dialog = Some((receive, App::open_file));
    harness.run();
    for name in ["New File", "Load File"] {
        let button = harness.get_by_role_and_label(Role::Button, name);
        assert!(button.accesskit_node().is_disabled(), "{name}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_start_buttons_leave_when_a_file_opens_and_return_when_every_tab_closes() {
    let dir = temp_dir("ui-start-states");
    let mut harness = harness(&dir, "", |config| config.file_name = None);
    assert_eq!(start_buttons(&harness), 2);

    let new = dir.join("new.txt");
    // Clicking New File would start a real file dialog; its result is handed over instead.
    dialog_returned(harness.state_mut(), Some(new.clone()), App::create_file);
    harness.run();
    assert_eq!(std::fs::read_to_string(&new).unwrap(), "");
    assert_eq!(
        tab(&harness, "new.txt").accesskit_node().is_selected(),
        Some(true)
    );
    assert_eq!(start_buttons(&harness), 0);
    assert!(add_row_enabled(&harness));

    close_tab(&mut harness, "new.txt", "Close tab");
    assert_eq!(start_buttons(&harness), 2);
    assert!(!add_row_enabled(&harness));
    assert_eq!(AppConfig::load(&dir.join("config.toml")).unwrap().files, []);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_tab_whose_file_is_missing_keeps_the_hint_without_start_buttons() {
    let dir = temp_dir("ui-start-missing");
    let gone = dir.join("gone.txt").to_string_lossy().into_owned();
    let harness = harness(&dir, "", |config| config.file_name = Some(gone));

    tab(&harness, "gone.txt");
    harness.get_by_label_contains("No file loaded. Use New File or Load File");
    assert_eq!(start_buttons(&harness), 0);
    assert!(!add_row_enabled(&harness));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_tab_cannot_be_closed_while_the_edit_dialog_is_open() {
    let dir = temp_dir("ui-tabs-editing");
    let mut harness = two_tabs(&dir, true);

    harness.get_by_role_and_label(Role::Label, "Report").click();
    harness.run();

    assert!(
        harness
            .get_by_role_and_label(Role::Button, "Close Work")
            .accesskit_node()
            .is_disabled()
    );
    let _ = std::fs::remove_dir_all(dir);
}

// Moving an item to another open file.

#[test]
fn move_to_is_hidden_with_a_single_file() {
    let dir = temp_dir("ui-move-single");
    let mut harness = harness(&dir, "Alpha\n", |_| {});

    edit_row(&mut harness, "Alpha");

    assert!(harness.query_by_label("Move to…").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_item_moves_to_another_tab_after_asking() {
    let dir = temp_dir("ui-move");
    let mut harness = two_tabs(&dir, false);

    edit_row(&mut harness, "Alpha");
    harness.get_by_label("Move to…").click();
    harness.run();
    harness.get_by_role_and_label(Role::Button, "Work").click();
    harness.run();
    harness.get_by_label("Move this item to Work?");
    harness.get_by_role_and_label(Role::Button, "Keep").click();
    harness.run();
    assert!(harness.query_by_label("Move this item to Work?").is_none());

    harness.get_by_label("Move to…").click();
    harness.run();
    harness.get_by_role_and_label(Role::Button, "Work").click();
    harness.run();
    harness.get_by_role_and_label(Role::Button, "Move").click();
    harness.run();

    assert!(harness.query_by_label("Edit Item").is_none());
    assert_eq!(file_lines(&dir), Vec::<String>::new());
    let work = std::fs::read_to_string(dir.join("work.txt")).unwrap();
    assert!(
        work.lines().nth(1).is_some_and(|l| l.ends_with("Alpha")),
        "{work}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

// The update notice and its settings.

#[cfg(feature = "update-check")]
#[test]
fn a_newer_release_shows_the_notice_download_opens_it_and_close_hides_it() {
    let dir = temp_dir("ui-update-notice");
    let (url, server) = serve_release("999.0.0");
    let mut harness = harness_at(&dir, "Alpha\n", url, |config| {
        config.check_for_updates = true;
    });
    // Due at once instead of a few seconds after start.
    harness.state_mut().updates.set(true, Instant::now());
    wait_for_notice(&mut harness);
    server.join().unwrap();

    harness.get_by_label("Download").click();
    harness.step();
    let opened: Vec<_> = harness
        .output()
        .platform_output
        .commands
        .iter()
        .filter_map(|command| match command {
            egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(opened, ["https://rtm.example/news/999.0.0/"]);
    harness.run();
    // Download leaves the notice, so the page can be opened again.
    harness.get_by_label(NOTICE);

    harness.get_by_label("Close the update notice").click();
    harness.run();
    assert!(harness.query_by_label(NOTICE).is_none());
    // A later answer does not bring it back in this run.
    harness.state_mut().updates.notice = Some(Notice {
        version: "999.0.1".to_owned(),
        url: "https://rtm.example/news/999.0.1/".to_owned(),
    });
    harness.run();
    assert!(harness.query_by_label_contains("is available").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(feature = "update-check")]
#[test]
fn settings_turns_the_check_on_and_picks_the_channel() {
    let dir = temp_dir("ui-update-settings");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    open_menu(&mut harness);
    entry(&harness, "Settings…").click();
    harness.run();
    assert!(
        harness
            .get_by_role_and_label(Role::RadioButton, "Beta")
            .accesskit_node()
            .is_disabled(),
        "the channel waits for the check"
    );
    harness
        .get_by_role_and_label(Role::CheckBox, "Check for updates")
        .click();
    harness.run();
    harness
        .get_by_role_and_label(Role::RadioButton, "Beta")
        .click();
    harness.run();
    harness.get_by_label("Save").click();
    harness.run();

    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert!(config.check_for_updates);
    assert_eq!(config.update_channel, "beta");
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(feature = "update-check")]
#[test]
fn turning_the_check_off_hides_the_notice() {
    let dir = temp_dir("ui-update-off");
    let mut harness = harness(&dir, "Alpha\n", |config| config.check_for_updates = true);
    harness.state_mut().updates.notice = Some(Notice {
        version: "999.0.0".to_owned(),
        url: "https://rtm.example/news/999.0.0/".to_owned(),
    });
    harness.run();
    harness.get_by_label(NOTICE);

    open_menu(&mut harness);
    entry(&harness, "Settings…").click();
    harness.run();
    harness
        .get_by_role_and_label(Role::CheckBox, "Check for updates")
        .click();
    harness.run();
    harness.get_by_label("Save").click();
    harness.run();

    assert!(harness.query_by_label(NOTICE).is_none());
    assert!(
        !AppConfig::load(&dir.join("config.toml"))
            .unwrap()
            .check_for_updates
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(not(feature = "update-check"))]
#[test]
fn a_build_without_the_check_has_no_update_settings() {
    let dir = temp_dir("ui-update-none");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    open_menu(&mut harness);
    entry(&harness, "Settings…").click();
    harness.run();
    harness.get_by_label("Sync every");
    assert!(harness.query_by_label("Check for updates").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

// Projects and contexts in the sidebar.

/// The sidebar's tag rows, as `<tag> <open count>`, in order: each tag button followed by its
/// count label, with ` (selected)` while the tag filters the list.
fn tag_rows(harness: &Harness<'_, App>) -> Vec<String> {
    let widgets = by().predicate(|node| matches!(node.role(), Role::Button | Role::Label));
    let texts: Vec<(String, bool)> = harness
        .query_all(widgets)
        .filter_map(|node| {
            let node = node.accesskit_node();
            let text = node.label().or_else(|| node.value())?;
            Some((text, node.toggled() == Some(egui::accesskit::Toggled::True)))
        })
        .collect();
    texts
        .windows(2)
        .filter(|pair| pair[0].0.starts_with(['+', '@']) && pair[1].0.parse::<usize>().is_ok())
        .map(|pair| {
            let selected = if pair[0].1 { " (selected)" } else { "" };
            format!("{} {}{selected}", pair[0].0, pair[1].0)
        })
        .collect()
}

#[test]
fn the_sidebar_lists_projects_and_contexts_with_open_counts() {
    let dir = temp_dir("ui-tags");
    let contents = "Write the report +work @office\nCall the client +Work @phone\n\
                    x 2026-01-01 Plant bulbs +garden\n";
    let mut harness = harness(&dir, contents, |_| {});
    // A tag on done items only is listed only while done items are shown.
    assert_eq!(tag_rows(&harness), ["+work 2", "@office 1", "@phone 1"]);
    harness.get_by_label("Show completed items").click();
    harness.run();
    assert_eq!(
        tag_rows(&harness),
        ["+garden 0", "+work 2", "@office 1", "@phone 1"]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_entry_leaves_with_its_last_active_item_and_returns_with_a_new_one() {
    let dir = temp_dir("ui-tags-active");
    let mut harness = harness(&dir, "Fix the fence +home @garden\n", |_| {});
    assert_eq!(tag_rows(&harness), ["+home 1", "@garden 1"]);

    harness
        .get_by_role_and_label(Role::CheckBox, "Fix the fence")
        .click();
    harness.run();
    assert!(tag_rows(&harness).is_empty());
    harness.get_by_label("No projects");
    harness.get_by_label("No contexts");

    // Marked not done (from the list showing done items, then hidden again).
    harness.get_by_label("Show completed items").click();
    harness.run();
    harness
        .get_by_role_and_label(Role::CheckBox, "Fix the fence")
        .click();
    harness.run();
    harness.get_by_label("Show completed items").click();
    harness.run();
    assert_eq!(tag_rows(&harness), ["+home 1", "@garden 1"]);

    // Done again, then a new item carrying the tags.
    harness
        .get_by_role_and_label(Role::CheckBox, "Fix the fence")
        .click();
    harness.run();
    assert!(tag_rows(&harness).is_empty());
    let input = harness.get_by_role(Role::TextInput);
    input.focus();
    input.type_text("Paint the fence +home @garden");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(tag_rows(&harness), ["+home 1", "@garden 1"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_sidebar_follows_changes_and_tabs() {
    let dir = temp_dir("ui-tags-follow");
    let mut harness = two_tabs(&dir, false);
    harness.get_by_label("No projects");
    harness.get_by_label("No contexts");

    let input = harness.get_by_role(Role::TextInput);
    input.focus();
    input.type_text("Water plants +home");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(tag_rows(&harness), ["+home 1"]);

    harness
        .get_by_role_and_label(Role::CheckBox, "Water plants")
        .click();
    harness.run();
    assert!(tag_rows(&harness).is_empty());

    tab(&harness, "Work").click();
    harness.run();
    assert!(tag_rows(&harness).is_empty());
    harness.get_by_label("No projects");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_collapsed_section_is_saved_and_stays_collapsed() {
    let dir = temp_dir("ui-tags-collapse");
    let contents = "Write the report +work @office\n";
    let mut harness = harness(&dir, contents, |_| {});

    harness.get_by_label("Projects").click();
    harness.run();
    assert_eq!(tag_rows(&harness), ["@office 1"]);
    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert!(config.projects_collapsed && !config.contexts_collapsed);

    // A new start on the saved config.
    let config_path = dir.join("config.toml");
    let mut harness = Harness::builder()
        .with_size(WIDE)
        .with_max_steps(60)
        .build_eframe(|cc| App::with_config(cc, config_path, closed_url(), LockDir::Shared, None));
    harness.run();
    assert_eq!(tag_rows(&harness), ["@office 1"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_long_tag_list_scrolls_above_the_total() {
    let dir = temp_dir("ui-tags-overflow");
    let contents: String = (0..80)
        .map(|i| format!("Item {i} +project{i:02}\n"))
        .collect();
    let harness = harness(&dir, &contents, |_| {});
    let total = harness.get_by_label("Total items: 80");
    let bottom = total.accesskit_node().bounding_box().unwrap().y1;
    assert!(bottom <= 650.0, "{bottom}");
    let _ = std::fs::remove_dir_all(dir);
}

// Filtering from the sidebar.

const TAGGED: &str = "Write the report +work @office\nCall the client +work @phone\n\
                      Fix the fence +home @phone\nx 2026-01-01 Plant bulbs +garden\n";

#[test]
fn clicking_a_tag_filters_the_list_and_clicking_it_again_shows_all() {
    let dir = temp_dir("ui-filter-tag");
    let mut harness = harness(&dir, TAGGED, |_| {});
    let config = std::fs::read_to_string(dir.join("config.toml")).unwrap();

    harness.get_by_label("+work").click();
    harness.run();
    assert_eq!(rows(&harness), ["Write the report", "Call the client"]);
    assert!(tag_rows(&harness).contains(&"+work 2 (selected)".to_owned()));

    harness.get_by_label("+work").click();
    harness.run();
    assert_eq!(
        rows(&harness),
        ["Write the report", "Call the client", "Fix the fence"]
    );
    // The selection is not saved.
    assert_eq!(
        std::fs::read_to_string(dir.join("config.toml")).unwrap(),
        config
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn every_selected_tag_must_match_and_clear_filter_shows_all() {
    let dir = temp_dir("ui-filter-clear");
    let mut harness = harness(&dir, TAGGED, |_| {});

    harness.get_by_label("+work").click();
    harness.run();
    harness.get_by_label("@phone").click();
    harness.run();
    assert_eq!(rows(&harness), ["Call the client"]);

    harness.get_by_label("Clear filter (2)").click();
    harness.run();
    assert_eq!(
        rows(&harness),
        ["Write the report", "Call the client", "Fix the fence"]
    );
    assert!(harness.query_by_label_contains("Clear filter").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_tag_filter_combines_with_the_view_settings() {
    let dir = temp_dir("ui-filter-view");
    let mut harness = harness(&dir, TAGGED, |_| {});

    harness.get_by_label("Show completed items").click();
    harness.run();
    harness.get_by_label("+garden").click();
    harness.run();
    assert_eq!(rows(&harness), ["Plant bulbs"]);

    // The selected tag stays listed once done items are hidden.
    harness.get_by_label("Show completed items").click();
    harness.run();
    assert!(rows(&harness).is_empty());
    harness.get_by_label("No items found.");
    assert!(tag_rows(&harness).contains(&"+garden 0 (selected)".to_owned()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_selected_tag_stays_listed_after_its_last_active_item_is_done() {
    let dir = temp_dir("ui-filter-done");
    let mut harness = harness(&dir, TAGGED, |_| {});

    harness.get_by_label("+home").click();
    harness.run();
    harness
        .get_by_role_and_label(Role::CheckBox, "Fix the fence")
        .click();
    harness.run();
    assert!(rows(&harness).is_empty());
    assert!(tag_rows(&harness).contains(&"+home 0 (selected)".to_owned()));
    harness.get_by_label("Clear filter (1)");

    harness.get_by_label("+home").click();
    harness.run();
    assert!(
        !tag_rows(&harness)
            .iter()
            .any(|row| row.starts_with("+home"))
    );
    assert_eq!(rows(&harness), ["Write the report", "Call the client"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn each_tab_keeps_its_own_selection() {
    let dir = temp_dir("ui-filter-tabs");
    let work = dir.join("work.txt");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&work, "Slides +talk\nFlights +travel\n").unwrap();
    let mut harness = harness(&dir, TAGGED, |config| {
        let todo = config.file_name.clone().unwrap();
        config.add_file(&todo);
        config.add_file(&work.to_string_lossy());
        config.files.last_mut().unwrap().name = Some("Work".into());
    });

    harness.get_by_label("+home").click();
    harness.run();
    assert_eq!(rows(&harness), ["Fix the fence"]);

    tab(&harness, "Work").click();
    harness.run();
    assert_eq!(rows(&harness), ["Slides", "Flights"]);
    assert!(harness.query_by_label_contains("Clear filter").is_none());

    tab(&harness, "todo.txt").click();
    harness.run();
    assert_eq!(rows(&harness), ["Fix the fence"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_selected_tag_that_leaves_the_file_leaves_the_selection() {
    let dir = temp_dir("ui-filter-prune");
    let mut harness = harness(&dir, TAGGED, |_| {});

    harness.get_by_label("+home").click();
    harness.run();
    assert_eq!(rows(&harness), ["Fix the fence"]);

    click_row(&harness, "Fix the fence +home @phone", Side::Start);
    harness.run();
    harness.get_by_label("Delete item").click();
    harness.run();
    harness.get_by_label("Delete").click();
    harness.run();

    assert_eq!(rows(&harness), ["Write the report", "Call the client"]);
    assert!(harness.query_by_label_contains("Clear filter").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

// A file's archive settings.

fn use_app_wide<'h>(harness: &'h Harness<'_, App>) -> egui_kittest::Node<'h> {
    harness.get_by(|node| {
        node.role() == Role::CheckBox
            && node
                .label()
                .is_some_and(|label| label.starts_with("Use the app-wide setting"))
    })
}

#[test]
fn a_tab_s_archive_settings_turn_archiving_on_for_its_file_and_back() {
    let dir = temp_dir("ui-archive-settings");
    let mut harness = harness(&dir, "Alpha\nx 2026-01-02 Pay rent\n", |_| {});
    open_archive_settings(&mut harness, "todo.txt");
    assert!(harness.query_by_label_contains("done.txt").is_some());
    use_app_wide(&harness).click();
    harness.run();
    harness
        .get_by_role_and_label(Role::CheckBox, "Archive done items automatically")
        .click();
    harness.run();
    harness.get_by_label("Save").click();
    harness.run();

    // The config holds the plain Windows form, not `canonicalize`'s verbatim one.
    let path = resolve(&dir.join("todo.txt")).unwrap();
    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert_eq!(config.archive_rule(&path), (true, 30));
    // On now, so the file is archived at once.
    assert_eq!(file_lines(&dir), ["Alpha"]);

    open_archive_settings(&mut harness, "todo.txt");
    use_app_wide(&harness).click();
    harness.run();
    harness.get_by_label("Save").click();
    harness.run();
    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    let entry = config.entry(&path).unwrap();
    assert_eq!(
        (entry.auto_archive, entry.archive_older_than_days),
        (None, None)
    );
    let _ = std::fs::remove_dir_all(dir);
}

// Renaming a tab.

/// Right-clicks the tab `name` and picks Rename tab from its context menu.
fn start_rename(harness: &mut Harness<'_, App>, name: &str) {
    tab(harness, name).click_secondary();
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "Rename tab")
        .click();
    harness.run();
}

/// The text field editing a tab's name, found by the name it holds: the quick-add input is a
/// text field too.
fn name_field<'h>(harness: &'h Harness<'_, App>, name: &'h str) -> egui_kittest::Node<'h> {
    harness.get(by().role(Role::TextInput).value(name))
}

/// The `name` of the `[[files]]` entry of `file` in `dir`'s config. The entry keeps the path the
/// harness wrote until a save stores the resolved one (the temp dir is a symlink on macOS).
fn saved_name(dir: &Path, file: &str) -> Option<String> {
    let config = AppConfig::load(&dir.join("config.toml")).unwrap();
    let path = dir.join(file);
    let canonical = resolve(&path).unwrap();
    config
        .entry(&canonical)
        .or(config.entry(&path))
        .unwrap()
        .name
        .clone()
}

#[test]
fn rename_from_the_context_menu_relabels_the_tab_and_saves_the_name() {
    let dir = temp_dir("ui-tabs-rename");
    let mut harness = two_tabs(&dir, false);

    start_rename(&mut harness, "todo.txt");
    assert!(name_field(&harness, "todo.txt").is_focused());
    // The name is selected, so typing replaces it.
    name_field(&harness, "todo.txt").type_text("Personal");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();

    tab(&harness, "Personal");
    assert!(
        harness
            .query_by_role_and_label(Role::Tab, "todo.txt")
            .is_none()
    );
    assert_eq!(saved_name(&dir, "todo.txt").as_deref(), Some("Personal"));
    assert_eq!(file_lines(&dir), ["Alpha"]);
    assert!(!dir.join("Personal").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_context_menu_entry_picked_by_keyboard_closes_the_menu() {
    let dir = temp_dir("ui-tabs-menu-keyboard");
    let mut harness = two_tabs(&dir, false);

    tab(&harness, "todo.txt").click_secondary();
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "Rename tab")
        .focus();
    harness.key_press(Key::Space);
    harness.run();

    name_field(&harness, "todo.txt");
    assert!(harness.query_by_label("Archive Settings…").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn escape_cancels_a_rename() {
    let dir = temp_dir("ui-tabs-rename-escape");
    let mut harness = two_tabs(&dir, false);

    start_rename(&mut harness, "todo.txt");
    name_field(&harness, "todo.txt").type_text("Personal");
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();

    assert!(
        harness
            .query(by().role(Role::TextInput).value("Personal"))
            .is_none()
    );
    tab(&harness, "todo.txt");
    assert!(
        harness
            .query_by_role_and_label(Role::Tab, "Personal")
            .is_none()
    );
    assert_eq!(saved_name(&dir, "todo.txt"), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn clearing_the_name_shows_the_file_name_again() {
    let dir = temp_dir("ui-tabs-rename-clear");
    let mut harness = two_tabs(&dir, false);

    start_rename(&mut harness, "Work");
    // The name is selected, so Backspace clears it.
    harness.key_press(Key::Backspace);
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();

    tab(&harness, "work.txt");
    assert_eq!(saved_name(&dir, "work.txt"), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn clicking_another_tab_keeps_the_new_name_and_switches() {
    let dir = temp_dir("ui-tabs-rename-switch");
    let mut harness = two_tabs(&dir, false);

    start_rename(&mut harness, "todo.txt");
    name_field(&harness, "todo.txt").type_text("Personal");
    harness.run();
    tab(&harness, "Work").click();
    harness.run();

    tab(&harness, "Personal");
    assert_eq!(saved_name(&dir, "todo.txt").as_deref(), Some("Personal"));
    assert_eq!(rows(&harness), ["Report"]);
    let _ = std::fs::remove_dir_all(dir);
}

// Filtering by a tag clicked in an item row.

/// Where `click_row` clicks in a row's text.
enum Side {
    /// Near the left end: the description.
    Start,
    /// Near the right end of the last line: the row's last section.
    End,
}

/// The point `click_row` and `tap_row` hit in the text of the row `text` (its full text, tags
/// included). kittest clicks a node at its centre, which may fall on a tag; this is a few pixels
/// in from one end instead.
fn row_point(harness: &Harness<'_, App>, text: &str, side: Side) -> egui::Pos2 {
    let rect = harness.get_by_role_and_label(Role::Label, text).rect();
    match side {
        Side::Start => egui::pos2(rect.left() + 3.0, rect.top() + 5.0),
        Side::End => egui::pos2(rect.right() - 3.0, rect.bottom() - 5.0),
    }
}

/// A tap as a touch screen sends it: the pointer is gone in the frame that releases it.
fn tap_row(harness: &mut Harness<'_, App>, text: &str, side: Side) {
    let pos = row_point(harness, text, side);
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::default(),
    };
    // Pushed as one batch: `Harness::event` would run a frame between the two.
    (harness.input_mut().events).extend([egui::Event::PointerMoved(pos), button(true)]);
    harness.step();
    (harness.input_mut().events).extend([button(false), egui::Event::PointerGone]);
    harness.step();
}

/// Clicks inside the text of the row `text`, as a mouse does.
fn click_row(harness: &Harness<'_, App>, text: &str, side: Side) {
    let pos = row_point(harness, text, side);
    harness.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        });
    }
}

#[test]
fn clicking_a_tag_in_a_row_filters_by_it_and_clicking_it_again_shows_all() {
    let dir = temp_dir("ui-row-tag");
    let mut harness = harness(&dir, TAGGED, |_| {});

    click_row(&harness, "Write the report +work @office", Side::End);
    harness.run();
    assert_eq!(rows(&harness), ["Write the report"]);
    assert!(tag_rows(&harness).contains(&"@office 1 (selected)".to_owned()));
    assert!(harness.query_by_label("Save").is_none());

    click_row(&harness, "Write the report +work @office", Side::End);
    harness.run();
    assert_eq!(
        rows(&harness),
        ["Write the report", "Call the client", "Fix the fence"]
    );
    assert!(harness.query_by_label_contains("Clear filter").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_tag_clicked_in_a_row_combines_with_the_sidebar_selection() {
    let dir = temp_dir("ui-row-tag-combine");
    let mut harness = harness(&dir, TAGGED, |_| {});

    harness.get_by_label("+work").click();
    harness.run();
    click_row(&harness, "Call the client +work @phone", Side::End);
    harness.run();
    assert_eq!(rows(&harness), ["Call the client"]);
    harness.get_by_label("Clear filter (2)");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn clicking_the_description_of_a_row_still_edits_it() {
    let dir = temp_dir("ui-row-tag-edit");
    let mut harness = harness(&dir, TAGGED, |_| {});

    click_row(&harness, "Write the report +work @office", Side::Start);
    harness.run();
    harness.get_by_label("Save");
    assert!(harness.query_by_label_contains("Clear filter").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_row_tag_matches_the_selection_whatever_its_case() {
    let dir = temp_dir("ui-row-tag-case");
    let contents = "Write the report +work\nCall the client +Work\nFix the fence\n";
    let mut harness = harness(&dir, contents, |_| {});

    harness.get_by_label("+work").click();
    harness.run();
    assert_eq!(rows(&harness), ["Write the report", "Call the client"]);

    click_row(&harness, "Call the client +Work", Side::End);
    harness.run();
    assert_eq!(
        rows(&harness),
        ["Write the report", "Call the client", "Fix the fence"]
    );
    assert!(harness.query_by_label_contains("Clear filter").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_click_past_the_end_of_a_wrapped_rows_last_line_edits() {
    let dir = temp_dir("ui-row-tag-wrap");
    let long = "Write the long report ".repeat(12);
    let text = format!("{}+work", long);
    let mut harness = harness(&dir, &format!("{text}\nFix the fence\n"), |_| {});

    let rect = harness.get_by_role_and_label(Role::Label, &text).rect();
    assert!(rect.height() > 30.0, "the row wraps");
    click_row(&harness, &text, Side::End);
    harness.run();
    harness.get_by_label("Save");
    assert!(harness.query_by_label_contains("Clear filter").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

// Links in item text.

/// The URLs the last frame asked the OS to open.
fn opened_urls(harness: &Harness<'_, App>) -> Vec<String> {
    (harness.output().platform_output.commands.iter())
        .filter_map(|command| match command {
            egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        })
        .collect()
}

const LINKED_LINE: &str = "Read https://example.com/ticket/42";
const LINKED: &str = "Read https://example.com/ticket/42\nFix the fence\n";

#[test]
fn clicking_a_link_in_a_row_opens_it_and_leaves_the_item_alone() {
    let dir = temp_dir("ui-row-link");
    let mut harness = harness(&dir, LINKED, |_| {});

    click_row(&harness, "Read https://example.com/ticket/42", Side::End);
    harness.step();
    assert_eq!(opened_urls(&harness), ["https://example.com/ticket/42"]);
    harness.run();
    assert!(harness.query_by_label("Save").is_none());
    assert_eq!(
        std::fs::read_to_string(dir.join("todo.txt")).unwrap(),
        LINKED
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn clicking_the_text_before_a_link_still_edits() {
    let dir = temp_dir("ui-row-link-edit");
    let mut harness = harness(&dir, LINKED, |_| {});

    click_row(&harness, "Read https://example.com/ticket/42", Side::Start);
    harness.step();
    assert!(opened_urls(&harness).is_empty());
    harness.run();
    harness.get_by_label("Save");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tapping_a_link_or_a_tag_in_a_row_does_what_a_click_does() {
    let dir = temp_dir("ui-row-tap");
    let text = format!("{LINKED_LINE}\nWater the plants +home\n");
    let mut harness = harness(&dir, &text, |_| {});

    tap_row(&mut harness, LINKED_LINE, Side::End);
    assert_eq!(opened_urls(&harness), ["https://example.com/ticket/42"]);
    harness.run();
    assert!(harness.query_by_label("Save").is_none());

    tap_row(&mut harness, "Water the plants +home", Side::End);
    harness.run();
    assert!(harness.query_by_label("Save").is_none());
    harness.get_by_label_contains("Clear filter");
    let _ = std::fs::remove_dir_all(dir);
}

// Sync activity: scratch git remotes and clones on local paths, no network. A spinner repaints
// every frame, so these tests step instead of `run`, which waits for a frame without a repaint.

/// Whether a spinner named `name` is shown.
fn spinning(harness: &Harness<'_, App>, name: &str) -> bool {
    harness
        .query_all_by_role(Role::ProgressIndicator)
        .any(|node| node.accesskit_node().label().as_deref() == Some(name))
}

#[test]
fn a_spinner_replaces_the_checking_and_syncing_labels() {
    let dir = remote_and_clones("ui-spinner", "Alpha\n");
    let file = dir.join("a/todo.txt");
    // The check on open waits for the write lock.
    let held = todotxt::WriteLock::acquire(&rtmsync::lock_target(&file)).unwrap();
    let mut harness = synced_harness(&dir);
    harness.step();
    assert!(spinning(&harness, "Checking…"));
    assert!(
        harness
            .query_by_role_and_label(Role::Label, "Checking…")
            .is_none()
    );

    drop(held);
    settle(&mut harness);
    assert_eq!(
        harness.query_all_by_role(Role::ProgressIndicator).count(),
        0
    );

    let held = todotxt::WriteLock::acquire(&rtmsync::lock_target(&file)).unwrap();
    harness.get_by_label("Sync now").click();
    // The click is handled after the header is drawn; the next frame shows the sync.
    harness.run_steps(2);
    assert!(spinning(&harness, "Syncing…"));
    assert!(
        harness
            .query_by_role_and_label(Role::Label, "Syncing…")
            .is_none()
    );

    // The list keeps taking input while the sync runs.
    let input = harness.get_by_role(Role::TextInput);
    input.focus();
    input.type_text("Bravo");
    harness.key_press(Key::Enter);
    harness.step();
    assert!(rows(&harness).iter().any(|row| row.ends_with("Bravo")));

    drop(held);
    settle(&mut harness);
    assert_eq!(
        harness.query_all_by_role(Role::ProgressIndicator).count(),
        0
    );
    let lines = file_lines(&dir.join("a"));
    assert!(lines.len() == 2 && lines[1].ends_with("Bravo"), "{lines:?}");
    assert_eq!(
        git(&dir.join("a"), &["log", "-1", "--format=%s"]),
        "rtm: add Bravo"
    );
    let _ = std::fs::remove_dir_all(dir);
}

// Exit: a close request is held back while the last sync runs.

/// Asks the window to close, as its close button does, and steps once.
fn request_close(harness: &mut Harness<'_, App>) {
    let root = harness
        .input_mut()
        .viewports
        .get_mut(&egui::ViewportId::ROOT);
    root.unwrap().events.push(egui::ViewportEvent::Close);
    harness.step();
}

/// Whether the last frame answered with `command`.
fn sent(harness: &Harness<'_, App>, command: egui::ViewportCommand) -> bool {
    harness.output().viewport_output[&egui::ViewportId::ROOT]
        .commands
        .contains(&command)
}

/// The synced app with an item added and committed, and the write lock held, so that the last
/// sync of the exit waits.
fn synced_and_held(name: &str) -> (PathBuf, Harness<'static, App>, WriteLock) {
    let dir = remote_and_clones(name, "Alpha\n");
    let mut harness = synced_harness(&dir);
    settle(&mut harness);
    let input = harness.get_by_role(Role::TextInput);
    input.focus();
    input.type_text("Bravo");
    harness.key_press(Key::Enter);
    settle(&mut harness);
    let held = WriteLock::acquire(&rtmsync::lock_target(&dir.join("a/todo.txt"))).unwrap();
    (dir, harness, held)
}

#[test]
fn the_exit_waits_for_the_last_sync_behind_an_overlay() {
    let (dir, mut harness, held) = synced_and_held("ui-exit-overlay");
    // The quick-add input has the focus when the window is closed.
    harness.get_by_role(Role::TextInput).focus();
    harness.step();
    request_close(&mut harness);

    assert!(sent(&harness, egui::ViewportCommand::CancelClose));
    // An area is laid out in its first frame and shown in the next.
    harness.step();
    assert!(spinning(&harness, "Exiting"));
    assert!(!add_row_enabled(&harness));
    harness.get_by_label("Close the window again to exit without waiting for the sync.");

    // Nothing under the overlay takes input.
    let before = file_lines(&dir.join("a"));
    harness.get_by_role(Role::TextInput).type_text("Charlie");
    harness.key_press(Key::Enter);
    harness.step();
    harness
        .get_by_role_and_label(Role::CheckBox, &before[0])
        .click();
    harness.step();
    assert_eq!(file_lines(&dir.join("a")), before);
    assert_eq!(rows(&harness).len(), 2);

    drop(held);
    let deadline = Instant::now() + Duration::from_secs(60);
    while !sent(&harness, egui::ViewportCommand::Close) {
        assert!(Instant::now() < deadline, "the exit never finished");
        harness.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    request_close(&mut harness);
    assert!(!sent(&harness, egui::ViewportCommand::CancelClose));
    assert_eq!(
        git(&dir.join("remote"), &["log", "-1", "--format=%s"]),
        "rtm: add Bravo"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_second_close_request_stops_the_wait_for_the_sync() {
    let (dir, mut harness, held) = synced_and_held("ui-exit-second");
    request_close(&mut harness);
    assert!(sent(&harness, egui::ViewportCommand::CancelClose));

    request_close(&mut harness);
    assert!(!sent(&harness, egui::ViewportCommand::CancelClose));

    drop(held);
    wait_idle(&mut harness);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_quit_shortcut_under_the_overlay_is_a_second_close_request() {
    let (dir, mut harness, held) = synced_and_held("ui-exit-quit");
    request_close(&mut harness);
    assert!(!sent(&harness, egui::ViewportCommand::Close));

    harness.event(egui::Event::Key {
        key: Key::Q,
        physical_key: Some(Key::Q),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    });
    harness.step();
    assert!(sent(&harness, egui::ViewportCommand::Close));

    drop(held);
    wait_idle(&mut harness);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn closing_without_a_repository_is_not_held_back() {
    let dir = temp_dir("ui-exit-none");
    let mut harness = harness(&dir, "Alpha\n", |_| {});

    request_close(&mut harness);

    assert!(!sent(&harness, egui::ViewportCommand::CancelClose));
    assert_eq!(
        harness.query_all_by_role(Role::ProgressIndicator).count(),
        0
    );
    assert!(add_row_enabled(&harness));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn repeated_uuids_are_shown_and_fixed_with_the_button() {
    let dir = temp_dir("ui-repeated-uuids");
    let uuid = "uuid:11111111-1111-4111-8111-111111111111";
    let todo = format!("Plan {uuid}\nCopy {uuid}\n");
    let mut harness = harness(&dir, &todo, |_| {});

    harness.get_by_label_contains("cannot be told apart: Plan; Copy.");
    assert!(harness.get_by_label("Add").accesskit_node().is_disabled());
    open_menu(&mut harness);
    let archive = entry(&harness, "Archive Done Items");
    assert!(archive.accesskit_node().is_disabled());
    harness.key_press(Key::Escape);
    harness.run();
    click_row(&harness, "Plan", Side::Start);
    harness.run();
    assert!(harness.query_by_label("Edit Item").is_none());
    harness
        .get_by_role_and_label(Role::CheckBox, "Plan")
        .click();
    harness.run();
    assert_eq!(
        file_lines(&dir),
        [format!("Plan {uuid}"), format!("Copy {uuid}")]
    );

    harness.get_by_label("Fix uuids").click();
    harness.run();

    assert!(harness.query_by_label_contains("share a uuid").is_none());
    assert!(!harness.get_by_label("Add").accesskit_node().is_disabled());
    assert_eq!(
        file_lines(&dir),
        [format!("Plan {uuid}"), "Copy".to_owned()]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn repeated_uuids_are_shown_and_fixed_before_a_link_cycle() {
    let dir = temp_dir("ui-link-cycle");
    let [a, b, c] = [
        "11111111-1111-4111-8111-111111111111",
        "22222222-2222-4222-8222-222222222222",
        "33333333-3333-4333-8333-333333333333",
    ];
    let todo =
        format!("Paint uuid:{a} sub:{b}\nSand uuid:{b} sub:{a}\nPlan uuid:{c}\nCopy uuid:{c}\n");
    let mut harness = harness(&dir, &todo, |_| {});

    harness.get_by_label_contains("share a uuid");
    assert!(harness.query_by_label_contains("link cycle").is_none());
    assert!(harness.query_by_label("Fix cycles").is_none());
    assert!(!add_row_enabled(&harness));

    harness.get_by_label("Fix uuids").click();
    harness.run();

    assert!(harness.query_by_label_contains("share a uuid").is_none());
    harness.get_by_label_contains("A sub: link cycle runs through: Paint; Sand.");
    assert!(!add_row_enabled(&harness));

    harness.get_by_label("Fix cycles").click();
    harness.run();

    assert!(harness.query_by_label_contains("link cycle").is_none());
    assert!(add_row_enabled(&harness));
    assert_eq!(
        file_lines(&dir),
        [
            format!("Paint uuid:{a}"),
            format!("Sand uuid:{b}"),
            format!("Plan uuid:{c}"),
            "Copy".to_owned(),
        ]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_link_cycle_is_shown_and_fixed_before_a_missing_parent() {
    let dir = temp_dir("ui-missing-parent");
    let [a, b, gone] = [
        "11111111-1111-4111-8111-111111111111",
        "22222222-2222-4222-8222-222222222222",
        "99999999-9999-4999-8999-999999999999",
    ];
    let todo = format!("Paint uuid:{a} sub:{b}\nSand uuid:{b} sub:{a}\nLost sub:{gone}\n");
    let mut harness = harness(&dir, &todo, |_| {});

    harness.get_by_label_contains("A sub: link cycle runs through: Paint; Sand.");
    assert!(
        harness
            .query_by_label_contains("not in this file")
            .is_none()
    );
    assert!(harness.query_by_label("Fix parents").is_none());
    assert!(!add_row_enabled(&harness));

    harness.get_by_label("Fix cycles").click();
    harness.run();

    assert!(harness.query_by_label_contains("link cycle").is_none());
    harness.get_by_label_contains("sub: names a parent that is not in this file, on: Lost.");
    assert!(!add_row_enabled(&harness));

    harness.get_by_label("Fix parents").click();
    harness.run();

    assert!(
        harness
            .query_by_label_contains("not in this file")
            .is_none()
    );
    assert!(add_row_enabled(&harness));
    assert_eq!(
        file_lines(&dir),
        [
            format!("Paint uuid:{a}"),
            format!("Sand uuid:{b}"),
            "Lost".to_owned(),
        ]
    );
    let _ = std::fs::remove_dir_all(dir);
}

// The item tree.

/// The items shown, in list order, with the left edge of each checkbox.
fn row_lefts(harness: &Harness<'_, App>) -> Vec<(String, f32)> {
    harness
        .get_all_by_role(Role::CheckBox)
        .filter_map(|node| Some((node.accesskit_node().label()?, node.rect().left())))
        .filter(|(label, _)| !FILTERS.contains(&label.as_str()))
        .collect()
}

#[test]
fn the_list_is_a_tree_indented_a_checkbox_column_per_level() {
    let dir = temp_dir("ui-tree");
    let a = "uuid:00000000-0000-0000-0000-00000000000a";
    let b = "uuid:00000000-0000-0000-0000-00000000000b";
    let contents = format!(
        "Root due:2020-03-01 {a}\nGrandchild sub:00000000-0000-0000-0000-00000000000b\n\
         Unrelated due:2020-02-01\nChild due:2020-01-01 {b} sub:00000000-0000-0000-0000-00000000000a\n"
    );
    let mut harness = harness(&dir, &contents, |_| {});

    let levels = |harness: &Harness<'_, App>| {
        let lefts = row_lefts(harness);
        let edge = lefts.iter().map(|(_, x)| *x).fold(f32::MAX, f32::min);
        let levels: Vec<_> = lefts
            .into_iter()
            .map(|(label, x)| {
                (
                    label,
                    ((x - edge) / 24.0).round() as usize,
                    (x - edge) % 24.0,
                )
            })
            .collect();
        assert!(
            levels.iter().all(|(_, _, rest)| rest.abs() < 0.5),
            "{levels:?}"
        );
        levels
            .into_iter()
            .map(|(label, level, _)| (label, level))
            .collect::<Vec<_>>()
    };
    let expect = |rows: &[(&str, usize)]| -> Vec<(String, usize)> {
        rows.iter()
            .map(|&(label, level)| (label.to_owned(), level))
            .collect()
    };
    assert_eq!(
        levels(&harness),
        expect(&[
            ("Unrelated", 0),
            ("Root", 0),
            ("Child", 1),
            ("Grandchild", 2)
        ])
    );

    harness.get_by_label("Reverse sort order").click();
    harness.run();
    assert_eq!(
        levels(&harness),
        expect(&[
            ("Root", 0),
            ("Child", 1),
            ("Grandchild", 2),
            ("Unrelated", 0)
        ])
    );
    let _ = std::fs::remove_dir_all(dir);
}

// The item menu.

const MENU_FILE: &str = "Parent\nOther\n";

/// Right-clicks `pos`, a point of the window.
fn right_click_at(harness: &Harness<'_, App>, pos: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::default(),
        });
    }
}

/// Right-clicks the text of the row `text` and opens its Add sub-item.
fn add_sub_item_from_menu(harness: &mut Harness<'_, App>, text: &str) {
    harness
        .get_by_role_and_label(Role::Label, text)
        .click_secondary();
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "Add sub-item")
        .click();
    harness.run();
}

fn type_in_add_row(harness: &mut Harness<'_, App>, text: &str) {
    harness.get_by_role(Role::TextInput).type_text(text);
    harness.key_press(Key::Enter);
    harness.run();
}

#[test]
fn a_right_click_on_the_text_and_on_the_blank_part_of_a_row_opens_its_menu() {
    let dir = temp_dir("ui-item-menu");
    let mut harness = harness(&dir, MENU_FILE, |_| {});

    harness
        .get_by_role_and_label(Role::Label, "Parent")
        .click_secondary();
    harness.run();
    harness.get_by_role_and_label(Role::Button, "Add sub-item");

    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.query_by_label("Add sub-item").is_none());

    let rect = harness.get_by_role_and_label(Role::Label, "Parent").rect();
    right_click_at(&harness, egui::pos2(rect.right() + 300.0, rect.center().y));
    harness.run();
    harness.get_by_role_and_label(Role::Button, "Add sub-item");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_rows_menu_sense_adds_no_tab_stop() {
    let dir = temp_dir("ui-item-menu-tab");
    let mut harness = harness(&dir, MENU_FILE, |_| {});

    harness.get_by_role_and_label(Role::Label, "Parent").focus();
    harness.key_press(Key::Tab);
    harness.run();

    let next = harness.get_by_role_and_label(Role::CheckBox, "Other");
    assert!(next.accesskit_node().is_focused());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_row_checkbox_and_text_keep_their_clicks_under_the_menus_click_sense() {
    let dir = temp_dir("ui-item-menu-clicks");
    let mut harness = harness(&dir, MENU_FILE, |_| {});

    harness
        .get_by_role_and_label(Role::CheckBox, "Parent")
        .click();
    harness.run();
    assert!(file_lines(&dir)[0].starts_with("x "));
    assert!(harness.query_by_label("Add sub-item").is_none());

    click_row(&harness, "Other", Side::Start);
    harness.run();
    harness.get_by_label("Save");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn add_sub_item_adds_sub_items_one_per_enter_until_stopped() {
    let dir = temp_dir("ui-add-sub-items");
    let mut harness = harness(&dir, MENU_FILE, |_| {});

    add_sub_item_from_menu(&mut harness, "Parent");
    harness.get_by_label("Sub-item of Parent");
    assert!(harness.query_by_label("Add sub-item").is_none());
    assert!(
        harness
            .get_by_role(Role::TextInput)
            .accesskit_node()
            .is_focused()
    );

    type_in_add_row(&mut harness, "One");
    type_in_add_row(&mut harness, "Two");

    let today = today();
    let lines = file_lines(&dir);
    let uuid = lines[0].strip_prefix("Parent uuid:").expect("{lines:?}");
    assert_eq!(
        lines[1..],
        [
            "Other".to_owned(),
            format!("{today} One sub:{uuid}"),
            format!("{today} Two sub:{uuid}"),
        ]
    );
    assert_eq!(rows(&harness), ["Parent", "One", "Two", "Other"]);
    let lefts = row_lefts(&harness);
    assert_eq!(lefts[1].1, lefts[0].1 + 24.0);
    assert_eq!(lefts[2].1, lefts[1].1);
    harness.get_by_label("Sub-item of Parent");

    harness.get_by_label("Stop adding sub-items").click();
    harness.run();
    assert!(harness.query_by_label("Sub-item of Parent").is_none());
    harness.get_by_role(Role::TextInput).focus();
    type_in_add_row(&mut harness, "Three");
    assert_eq!(file_lines(&dir)[4], format!("{today} Three"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn add_sub_item_is_disabled_on_a_done_item_and_move_to_and_delete_are_not() {
    let dir = temp_dir("ui-add-sub-item-done");
    let work = dir.join("work.txt");
    std::fs::write(&work, "Report\n").unwrap();
    let contents = "x 2026-01-02 2026-01-01 Done\nOpen\n";
    let mut harness = harness(&dir, contents, |config| {
        let todo = config.file_name.clone().unwrap();
        config.add_file(&todo);
        config.add_file(&work.to_string_lossy());
        config.show_completed_items = true;
    });

    harness
        .get_by_role_and_label(Role::Label, "Done")
        .click_secondary();
    harness.run();
    let enabled = |harness: &Harness<'_, App>, name: &str| {
        let entry = harness.get_by_role_and_label(Role::Button, name);
        !entry.accesskit_node().is_disabled()
    };
    assert!(!enabled(&harness, "Add sub-item"));
    assert!(enabled(&harness, "Move to"));
    assert!(enabled(&harness, "Delete"));
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::top_level("Plan", true, false)]
#[case::sub_item("Step", true, true)]
#[case::done("Done", false, false)]
fn make_sub_item_of_and_make_top_level_item_are_offered_where_they_apply(
    #[case] text: &str,
    #[case] sub_of: bool,
    #[case] top_level: bool,
) {
    let dir = temp_dir("ui-pick-menu");
    let uuid = "11111111-1111-4111-8111-111111111111";
    let contents = format!(
        "Plan uuid:{uuid}\nStep sub:{uuid}\nx 2026-01-02 2026-01-01 Done sub:{uuid}\nOther\n"
    );
    let mut harness = harness(&dir, &contents, |config| config.show_completed_items = true);

    harness
        .get_by_role_and_label(Role::Label, text)
        .click_secondary();
    harness.run();
    harness.get_by_role_and_label(Role::Button, "Delete");
    assert_eq!(
        harness.query_by_label("Make sub-item of…").is_some(),
        sub_of,
        "{text}"
    );
    assert_eq!(
        harness.query_by_label("Make top-level item").is_some(),
        top_level,
        "{text}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn make_top_level_item_moves_a_sub_item_to_the_top_level() {
    let dir = temp_dir("ui-make-top-level");
    let uuid = "11111111-1111-4111-8111-111111111111";
    let contents = format!("Plan uuid:{uuid}\nOther\nStep sub:{uuid}\n");
    let mut harness = harness(&dir, &contents, |_| {});
    assert_eq!(rows(&harness), ["Plan", "Step", "Other"]);

    pick_from_menu(&mut harness, "Step", "Make top-level item");

    assert_eq!(rows(&harness), ["Plan", "Other", "Step"]);
    assert_eq!(
        file_lines(&dir),
        [
            format!("Plan uuid:{uuid}"),
            "Other".to_owned(),
            "Step".to_owned()
        ]
    );
    let _ = std::fs::remove_dir_all(dir);
}

// Picking the new parent of an item in the list.

const UUID_A: &str = "11111111-1111-4111-8111-111111111111";
const UUID_B: &str = "22222222-2222-4222-8222-222222222222";
const LINE: &str = "Click the new parent of Step";

/// A top-level item, a sub-item with a sub-item of its own, a second top-level item with a tag and
/// a done item.
fn pick_file() -> String {
    format!(
        "Plan uuid:{UUID_A}\nStep uuid:{UUID_B} sub:{UUID_A}\nSub step sub:{UUID_B}\n\
         Other +work\nx 2026-01-02 2026-01-01 Done\n"
    )
}

fn pick_harness(dir: &Path) -> Harness<'static, App> {
    harness(dir, &pick_file(), |config| {
        config.show_completed_items = true
    })
}

/// Starts picking the parent of Step.
fn start_picking(harness: &mut Harness<'_, App>) {
    pick_from_menu(harness, "Step", "Make sub-item of…");
}

/// A left click at `pos`, a point of the window.
fn click_at(harness: &Harness<'_, App>, pos: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        });
    }
}

fn disabled(harness: &Harness<'_, App>, role: Role, label: &str) -> bool {
    harness
        .get_by_role_and_label(role, label)
        .accesskit_node()
        .is_disabled()
}

/// A point a few pixels in from the start of the text of the row `text`.
fn text_start(harness: &Harness<'_, App>, text: &str) -> egui::Pos2 {
    let rect = harness.get_by_role_and_label(Role::Label, text).rect();
    egui::pos2(rect.left() + 3.0, rect.top() + 5.0)
}

fn primary_button(harness: &Harness<'_, App>, pos: egui::Pos2, pressed: bool) {
    harness.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::default(),
    });
}

fn secondary_button(harness: &Harness<'_, App>, pos: egui::Pos2, pressed: bool) {
    harness.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::default(),
    });
}

/// Presses on the text of the row `from` and moves to `end`, the button down; stops there.
fn hold_row_at(harness: &mut Harness<'_, App>, from: &str, end: egui::Pos2) {
    let start = text_start(harness, from);
    harness.event(egui::Event::PointerMoved(start));
    primary_button(harness, start, true);
    harness.step();
    harness.event(egui::Event::PointerMoved(end));
    harness.step();
    harness.step();
}

/// `hold_row_at` the text of the row `to`; returns the point it stops at.
fn hold_row_over(harness: &mut Harness<'_, App>, from: &str, to: &str) -> egui::Pos2 {
    let end = text_start(harness, to);
    hold_row_at(harness, from, end);
    end
}

/// Drags the row `from` onto the row `to`: released with a pointer event over it, as `drop_at`
/// removes the pointer in the frame of the release.
fn drag_row(harness: &mut Harness<'_, App>, from: &str, to: &str) {
    let end = hold_row_over(harness, from, to);
    primary_button(harness, end, false);
    harness.run();
}

#[test]
fn a_row_dragged_onto_another_row_becomes_its_sub_item() {
    let dir = temp_dir("ui-drag");
    let mut harness = pick_harness(&dir);

    drag_row(&mut harness, "Step", "Other +work");

    assert_eq!(
        rows(&harness),
        ["Plan", "Other", "Step", "Sub step", "Done"]
    );
    let lines = file_lines(&dir);
    let uuid = lines[3].split("uuid:").nth(1).unwrap();
    assert!(lines[1].ends_with(&format!("sub:{uuid}")), "{lines:?}");
    assert_eq!(lines[2], format!("Sub step sub:{UUID_B}"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn picking_a_parent_shows_the_line_greys_the_add_row_and_a_click_on_a_row_moves_the_item() {
    let dir = temp_dir("ui-pick");
    let mut harness = pick_harness(&dir);
    assert_eq!(
        rows(&harness),
        ["Plan", "Step", "Sub step", "Other", "Done"]
    );

    start_picking(&mut harness);

    harness.get_by_label(LINE);
    assert!(
        harness
            .get_by_role(Role::TextInput)
            .accesskit_node()
            .is_disabled()
    );
    assert!(disabled(&harness, Role::Button, "Add"));
    assert!(!disabled(&harness, Role::Label, "Other +work"));
    assert!(!disabled(&harness, Role::Label, "Plan"));
    assert!(disabled(&harness, Role::Label, "Sub step"));
    assert!(disabled(&harness, Role::Label, "Done"));

    click_row(&harness, "Other +work", Side::Start);
    harness.run();

    assert!(harness.query_by_label(LINE).is_none());
    assert_eq!(
        rows(&harness),
        ["Plan", "Other", "Step", "Sub step", "Done"]
    );
    let lines = file_lines(&dir);
    let uuid = lines[3].split("uuid:").nth(1).unwrap();
    assert!(lines[1].ends_with(&format!("sub:{uuid}")), "{lines:?}");
    assert_eq!(lines[2], format!("Sub step sub:{UUID_B}"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn during_a_drag_the_rows_that_cannot_take_it_are_disabled_and_the_add_row_is_not() {
    let dir = temp_dir("ui-drag-look");
    let mut harness = pick_harness(&dir);

    hold_row_over(&mut harness, "Step", "Other +work");

    assert!(harness.query_by_label(LINE).is_none());
    assert!(disabled(&harness, Role::Label, "Sub step"));
    assert!(disabled(&harness, Role::Label, "Done"));
    assert!(!disabled(&harness, Role::Label, "Plan"));
    assert!(!disabled(&harness, Role::Label, "Other +work"));
    assert!(
        !harness
            .get_by_role(Role::TextInput)
            .accesskit_node()
            .is_disabled()
    );
    assert!(!disabled(&harness, Role::Button, "Add"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_sub_item_line_stays_during_a_drag_and_ends_with_a_drop_that_moves_an_item() {
    let dir = temp_dir("ui-drag-sub-item-line");
    let mut harness = pick_harness(&dir);
    pick_from_menu(&mut harness, "Plan", "Add sub-item");
    harness.get_by_label("Sub-item of Plan");

    let end = hold_row_over(&mut harness, "Other +work", "Plan");
    harness.get_by_label("Sub-item of Plan");
    primary_button(&harness, end, false);
    harness.run();

    assert!(harness.query_by_label("Sub-item of Plan").is_none());
    assert!(file_lines(&dir)[3].ends_with(&format!("sub:{UUID_A}")));
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
fn a_drop_below_the_dragged_row_or_on_a_done_row_changes_nothing(
    #[values("Sub step", "Done")] target: &str,
) {
    let dir = temp_dir("ui-drag-refused-row");
    let mut harness = pick_harness(&dir);

    drag_row(&mut harness, "Step", target);

    assert_eq!(file_lines(&dir).join("\n") + "\n", pick_file());
    assert!(!disabled(&harness, Role::Label, "Sub step"));
    assert!(harness.state().move_mode.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_drop_on_the_dragged_row_or_the_add_row_changes_nothing() {
    let dir = temp_dir("ui-drag-refused");
    let mut harness = pick_harness(&dir);

    // Away from its row and back onto it.
    hold_row_over(&mut harness, "Step", "Other +work");
    let back = text_start(&harness, "Step");
    harness.event(egui::Event::PointerMoved(back));
    harness.step();
    harness.step();
    primary_button(&harness, back, false);
    harness.run();
    assert_eq!(file_lines(&dir).join("\n") + "\n", pick_file());
    let add = harness.get_by_role(Role::TextInput).rect().center();
    hold_row_at(&mut harness, "Step", add);
    primary_button(&harness, add, false);
    harness.run();

    assert_eq!(file_lines(&dir).join("\n") + "\n", pick_file());
    assert!(!disabled(&harness, Role::Label, "Sub step"));
    assert!(harness.state().move_mode.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

// Released in a later frame.
#[rstest]
#[case::without_moving(0.0)]
#[case::after_a_move_of_3_points(3.0)]
fn a_short_press_is_still_a_click(#[case] slip: f32) {
    let dir = temp_dir("ui-drag-click");
    let mut harness = pick_harness(&dir);

    let start = text_start(&harness, "Other +work");
    harness.event(egui::Event::PointerMoved(start));
    primary_button(&harness, start, true);
    harness.step();
    let end = start + egui::vec2(slip, 0.0);
    harness.event(egui::Event::PointerMoved(end));
    harness.step();
    primary_button(&harness, end, false);
    harness.run();

    harness.get_by_label("Save");
    assert_eq!(file_lines(&dir).join("\n") + "\n", pick_file());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_held_press_is_a_drag_that_does_nothing_on_its_row() {
    let dir = temp_dir("ui-drag-held");
    let mut harness = pick_harness(&dir);

    // Held for over 0.8 s without moving: the drag starts in the fifth step, the look follows in
    // the sixth, and the release on its own row does nothing.
    let start = text_start(&harness, "Step");
    harness.event(egui::Event::PointerMoved(start));
    primary_button(&harness, start, true);
    for _ in 0..6 {
        harness.step();
    }
    assert!(disabled(&harness, Role::Label, "Sub step"));
    primary_button(&harness, start, false);
    harness.run();

    assert!(harness.query_by_label("Save").is_none());
    assert!(!disabled(&harness, Role::Label, "Sub step"));
    assert_eq!(file_lines(&dir).join("\n") + "\n", pick_file());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn escape_during_a_drag_ends_it_and_the_release_that_follows_moves_nothing() {
    let dir = temp_dir("ui-drag-escape");
    let mut harness = pick_harness(&dir);

    let end = hold_row_over(&mut harness, "Step", "Other +work");
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!disabled(&harness, Role::Label, "Sub step"));
    primary_button(&harness, end, false);
    harness.run();

    assert_eq!(file_lines(&dir).join("\n") + "\n", pick_file());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_done_row_the_secondary_button_and_a_picked_parent_start_no_drag() {
    let dir = temp_dir("ui-drag-none");
    let mut harness = pick_harness(&dir);

    // Checked while the button is down: the drag ends with the release anyway.
    let end = hold_row_over(&mut harness, "Done", "Other +work");
    assert!(harness.state().move_mode.is_none());
    assert!(!disabled(&harness, Role::Label, "Sub step"));
    primary_button(&harness, end, false);
    harness.run();

    let (start, end) = (
        text_start(&harness, "Step"),
        text_start(&harness, "Other +work"),
    );
    harness.event(egui::Event::PointerMoved(start));
    secondary_button(&harness, start, true);
    harness.step();
    harness.event(egui::Event::PointerMoved(end));
    harness.step();
    harness.step();
    assert!(harness.state().move_mode.is_none());
    assert!(!disabled(&harness, Role::Label, "Sub step"));
    secondary_button(&harness, end, false);
    harness.run();
    assert!(harness.state().move_mode.is_none());
    assert_eq!(file_lines(&dir).join("\n") + "\n", pick_file());

    // A press on a pickable row of the frozen list that ends on another one picks nothing.
    start_picking(&mut harness);
    drag_row(&mut harness, "Other +work", "Plan");
    harness.get_by_label(LINE);
    assert_eq!(file_lines(&dir).join("\n") + "\n", pick_file());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_row_under_a_dialog_is_not_dragged() {
    let dir = temp_dir("ui-drag-dialog");
    let mut harness = pick_harness(&dir);
    click_row(&harness, "Other +work", Side::Start);
    harness.run();
    harness.get_by_label("Save");

    drag_row(&mut harness, "Step", "Other +work");

    assert!(harness.state().move_mode.is_none());
    assert_eq!(file_lines(&dir).join("\n") + "\n", pick_file());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_row_held_at_the_bottom_edge_scrolls_the_list_and_a_drop_there_takes_a_row_from_out_of_view() {
    let dir = temp_dir("ui-drag-scroll");
    let contents: String = (1..=40).map(|n| format!("Item {n:02}\n")).collect();
    let mut harness = harness(&dir, &contents, |_| {});
    let top = |harness: &Harness<'_, App>| {
        let item = harness.get_by_role_and_label(Role::Label, "Item 05");
        item.rect().top()
    };
    let before = top(&harness);
    let at = egui::pos2(
        text_start(&harness, "Item 01").x,
        harness.ctx.content_rect().bottom() - 40.0,
    );

    hold_row_at(&mut harness, "Item 01", at);
    harness.run_steps(6);

    assert!(top(&harness) < before - 100.0, "{before} {}", top(&harness));
    primary_button(&harness, at, false);
    harness.run();
    let lines = file_lines(&dir);
    let uuid = lines[0].split("sub:").nth(1).expect("the item moved");
    let parent = lines
        .iter()
        .position(|line| line.contains(&format!("uuid:{uuid}")));
    // The first screen holds about ten rows.
    assert!(parent.is_some_and(|parent| parent >= 12), "{parent:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn after_a_touch_a_row_is_not_dragged() {
    let dir = temp_dir("ui-drag-touch");
    let mut harness = pick_harness(&dir);
    for phase in [egui::TouchPhase::Start, egui::TouchPhase::End] {
        harness.event(egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(0),
            phase,
            pos: egui::pos2(1.0, 1.0),
            force: None,
        });
        harness.step();
    }

    drag_row(&mut harness, "Step", "Other +work");

    assert_eq!(file_lines(&dir).join("\n") + "\n", pick_file());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_click_on_the_blank_part_of_a_row_that_can_be_picked_picks_it() {
    let dir = temp_dir("ui-pick-blank");
    let mut harness = pick_harness(&dir);
    start_picking(&mut harness);

    let rect = harness
        .get_by_role_and_label(Role::Label, "Other +work")
        .rect();
    click_at(&harness, egui::pos2(rect.right() + 300.0, rect.center().y));
    harness.run();

    assert!(harness.query_by_label(LINE).is_none());
    assert_eq!(
        rows(&harness),
        ["Plan", "Other", "Step", "Sub step", "Done"]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_click_on_a_tag_or_a_checkbox_of_a_row_that_can_be_picked_picks_the_row() {
    let dir = temp_dir("ui-pick-tag-checkbox");
    let mut harness = pick_harness(&dir);

    start_picking(&mut harness);
    click_row(&harness, "Other +work", Side::End);
    harness.run();
    assert!(harness.query_by_label(LINE).is_none());
    assert_eq!(
        rows(&harness),
        ["Plan", "Other", "Step", "Sub step", "Done"]
    );
    assert!(
        !tag_rows(&harness)
            .iter()
            .any(|row| row.contains("selected"))
    );

    // With pointer events at its rectangle, so the click falls through to the row.
    pick_from_menu(&mut harness, "Step", "Make sub-item of…");
    let rect = harness.get_by_role_and_label(Role::CheckBox, "Plan").rect();
    click_at(&harness, rect.center());
    harness.run();
    assert!(harness.query_by_label(LINE).is_none());
    assert_eq!(
        rows(&harness),
        ["Plan", "Step", "Sub step", "Other", "Done"]
    );
    assert!(
        !file_lines(&dir)
            .iter()
            .any(|line| line.starts_with("x ") && line.contains("Plan"))
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
fn the_moved_item_an_item_below_it_and_a_done_item_cannot_be_picked(
    #[values("Step", "Sub step", "Done")] text: &str,
) {
    let dir = temp_dir("ui-pick-refused");
    let mut harness = pick_harness(&dir);
    start_picking(&mut harness);

    click_row(&harness, text, Side::Start);
    harness.run();

    harness.get_by_label(LINE);
    assert_eq!(file_lines(&dir).join("\n") + "\n", pick_file());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn no_row_has_a_menu_in_the_pick_mode() {
    let dir = temp_dir("ui-pick-menu");
    let mut harness = pick_harness(&dir);
    start_picking(&mut harness);

    harness
        .get_by_role_and_label(Role::Label, "Other +work")
        .click_secondary();
    harness.run();
    assert!(harness.query_by_label("Delete").is_none());

    harness.get_by_label(LINE);
    assert_eq!(file_lines(&dir).join("\n") + "\n", pick_file());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn escape_and_the_cross_leave_the_pick_mode_with_the_file_unchanged() {
    let dir = temp_dir("ui-pick-leave");
    let mut harness = pick_harness(&dir);

    start_picking(&mut harness);
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.query_by_label(LINE).is_none());

    start_picking(&mut harness);
    harness
        .get_by_role_and_label(Role::Button, "Stop picking a parent")
        .click();
    harness.run();
    assert!(harness.query_by_label(LINE).is_none());
    assert!(!disabled(&harness, Role::Button, "Add"));
    assert_eq!(file_lines(&dir).join("\n") + "\n", pick_file());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn escape_with_the_title_bars_menu_open_closes_only_the_menu() {
    let dir = temp_dir("ui-pick-escape-menu");
    let mut harness = pick_harness(&dir);
    start_picking(&mut harness);

    open_menu(&mut harness);
    entry(&harness, "Settings");
    harness.key_press(Key::Escape);
    harness.run();

    assert!(harness.query_by_label("Settings").is_none());
    harness.get_by_label(LINE);

    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.query_by_label(LINE).is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_arrow_works_in_the_pick_mode_and_a_collapsed_item_picked_stays_collapsed() {
    let dir = temp_dir("ui-pick-collapse");
    let mut harness = pick_harness(&dir);
    pick_from_menu(&mut harness, "Other +work", "Make sub-item of…");
    let line = "Click the new parent of Other";

    for (arrow, rows_left) in [
        ("Collapse Plan", vec!["Plan", "Other", "Done"]),
        (
            "Expand Plan",
            vec!["Plan", "Step", "Sub step", "Other", "Done"],
        ),
        ("Collapse Plan", vec!["Plan", "Other", "Done"]),
    ] {
        harness.get_by_role_and_label(Role::Button, arrow).click();
        harness.run();
        assert_eq!(rows(&harness), rows_left);
        harness.get_by_label(line);
    }

    click_row(&harness, "Plan", Side::Start);
    harness.run();

    assert!(harness.query_by_label(line).is_none());
    harness.get_by_role_and_label(Role::Button, "Expand Plan");
    assert_eq!(rows(&harness), ["Plan", "Done"]);
    let lines = file_lines(&dir);
    assert_eq!(lines[3], format!("Other +work sub:{UUID_A}"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tab_and_enter_pick_a_row_by_keyboard() {
    let dir = temp_dir("ui-pick-keyboard");
    let mut harness = pick_harness(&dir);
    start_picking(&mut harness);

    harness
        .get_by_role_and_label(Role::Label, "Other +work")
        .focus();
    harness.key_press(Key::Enter);
    harness.run();

    assert!(harness.query_by_label(LINE).is_none());
    assert_eq!(
        rows(&harness),
        ["Plan", "Other", "Step", "Sub step", "Done"]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::over_blank(20.0, false)]
#[case::over_text(26.0, true)]
fn a_double_or_triple_click_on_make_sub_item_of_starts_the_mode_and_picks_nothing(
    #[case] down: f32,
    #[case] over_text: bool,
) {
    let contents = "Alpha\nBeta with a description long enough to lie under the menu\nGamma\n";
    // Low in the first row, so the entry lies over the second once the line shifts the list down:
    // over its blank part in one case, over its text in the other.
    let dir = temp_dir("ui-pick-double");
    // Frames 20 ms apart, so two clicks a few frames apart are a double-click.
    let mut harness = harness_stepping(&dir, contents, closed_url(), WIDE, 0.02, |_| {});
    let alpha = harness.get_by_role_and_label(Role::Label, "Alpha").rect();
    right_click_at(
        &harness,
        egui::pos2(alpha.center().x, alpha.center().y + down),
    );
    harness.run();
    let entry = harness
        .get_by_role_and_label(Role::Button, "Make sub-item of…")
        .rect();
    harness.event(egui::Event::PointerMoved(entry.center()));
    harness.step();
    // The right click and the first click of the double-click would make a triple-click.
    for _ in 0..20 {
        harness.step();
    }

    click_at(&harness, entry.center());
    harness.step();
    harness.step();
    let beta = harness.get_by_role_and_label(Role::Label, contents.lines().nth(1).unwrap());
    let row = beta.rect().expand2(egui::vec2(0.0, 10.0));
    assert!(row.contains(entry.center()), "{row:?} {entry:?}");
    if over_text {
        assert!(beta.rect().contains(entry.center()));
    }
    click_at(&harness, entry.center());
    harness.step();
    // A third click in a row is no pick either.
    click_at(&harness, entry.center());
    harness.step();
    harness.run();

    harness.get_by_label("Click the new parent of Alpha");
    assert_eq!(file_lines(&dir), contents.lines().collect::<Vec<_>>());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_entry_picked_by_keyboard_closes_the_item_menu() {
    let dir = temp_dir("ui-item-menu-keyboard");
    let mut harness = harness(&dir, MENU_FILE, |_| {});

    harness
        .get_by_role_and_label(Role::Label, "Parent")
        .click_secondary();
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "Add sub-item")
        .focus();
    harness.key_press(Key::Space);
    harness.run();

    harness.get_by_label("Sub-item of Parent");
    assert!(harness.query_by_label("Add sub-item").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_with_a_repeated_uuid_offers_no_item_menu() {
    let dir = temp_dir("ui-item-menu-broken");
    let uuid = "11111111-1111-4111-8111-111111111111";
    let contents = format!("Plan uuid:{uuid}\nCopy uuid:{uuid}\n");
    let mut harness = harness(&dir, &contents, |_| {});

    harness
        .get_by_role_and_label(Role::Label, "Plan")
        .click_secondary();
    harness.run();
    assert!(harness.query_by_label("Add sub-item").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// Right-clicks the text of the row `text` and picks `entry`.
fn pick_from_menu(harness: &mut Harness<'_, App>, text: &str, entry: &str) {
    harness
        .get_by_role_and_label(Role::Label, text)
        .click_secondary();
    harness.run();
    harness.get_by_role_and_label(Role::Button, entry).click();
    harness.run();
}

#[test]
fn the_menus_delete_asks_in_the_edit_dialog_before_removing_the_item_and_its_sub_items() {
    let dir = temp_dir("ui-menu-delete");
    let uuid = "11111111-1111-1111-1111-111111111111";
    let contents =
        format!("Parent uuid:{uuid}\nChild one sub:{uuid}\nUnrelated\nChild two sub:{uuid}\n");
    let mut harness = harness(&dir, &contents, |_| {});

    pick_from_menu(&mut harness, "Parent", "Delete");
    harness.get_by_label("Delete this item and 2 sub-items?");
    harness.get_by_role_and_label(Role::Button, "Keep").click();
    harness.run();
    assert_eq!(file_lines(&dir).len(), 4);
    harness
        .get_by_role_and_label(Role::Button, "Cancel")
        .click();
    harness.run();

    pick_from_menu(&mut harness, "Parent", "Delete");
    harness
        .get_by_role_and_label(Role::Button, "Delete")
        .click();
    harness.run();

    assert_eq!(file_lines(&dir), ["Unrelated"]);
    assert!(harness.query_by_label("Edit Item").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_menus_delete_inside_a_four_level_tree_takes_exactly_its_sub_tree() {
    let dir = temp_dir("ui-menu-delete-tree");
    let fixture = include_str!("../../../todotxt/tests/fixtures/item_tree.txt");
    let mut harness = harness(&dir, fixture, |_| {});
    let before = rows(&harness);
    // Seventeen items less the completed one, which the list hides.
    assert_eq!(before.len(), 16);

    pick_from_menu(&mut harness, "Replace the floor", "Delete");
    // Four visible sub-items and the completed one, which the list hides.
    harness.get_by_label("Delete this item and 5 sub-items?");
    harness
        .get_by_role_and_label(Role::Button, "Delete")
        .click();
    harness.run();

    let gone = [
        "Replace the floor",
        "Remove the old floor",
        "Tile the floor",
        "Order the tiles",
        "Rent a tile cutter",
    ];
    let expected: Vec<String> = before
        .iter()
        .filter(|row| !gone.iter().any(|name| row.contains(name)))
        .cloned()
        .collect();
    assert_eq!(before.len() - expected.len(), 5);
    assert_eq!(rows(&harness), expected);
    let left: Vec<&str> = fixture
        .lines()
        .filter(|line| {
            !(gone.iter().any(|name| line.contains(name)) || line.contains("Measure the floor"))
        })
        .collect();
    assert_eq!(left.len(), 11);
    assert_eq!(file_lines(&dir), left);
    assert!(harness.query_by_label("Edit Item").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_menus_move_to_asks_in_the_edit_dialog_before_moving_the_item() {
    let dir = temp_dir("ui-menu-move");
    let mut harness = two_tabs(&dir, false);

    harness
        .get_by_role_and_label(Role::Label, "Alpha")
        .click_secondary();
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "Move to")
        .click();
    harness.run();
    harness.get_by_role_and_label(Role::Button, "Work").click();
    harness.run();
    harness.get_by_label("Move this item to Work?");
    assert!(harness.query_by_label("Delete").is_none());
    harness.get_by_role_and_label(Role::Button, "Keep").click();
    harness.run();
    assert_eq!(file_lines(&dir), ["Alpha"]);
    harness
        .get_by_role_and_label(Role::Button, "Cancel")
        .click();
    harness.run();

    harness
        .get_by_role_and_label(Role::Label, "Alpha")
        .click_secondary();
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "Move to")
        .click();
    harness.run();
    harness.get_by_role_and_label(Role::Button, "Work").click();
    harness.run();
    harness.get_by_role_and_label(Role::Button, "Move").click();
    harness.run();

    assert!(harness.query_by_label("Edit Item").is_none());
    assert_eq!(file_lines(&dir), Vec::<String>::new());
    let work = std::fs::read_to_string(dir.join("work.txt")).unwrap();
    assert!(
        work.lines().nth(1).is_some_and(|l| l.ends_with("Alpha")),
        "{work}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_item_menu_has_no_move_to_with_a_single_file() {
    let dir = temp_dir("ui-menu-move-single");
    let mut harness = harness(&dir, "Alpha\n", |_| {});

    harness
        .get_by_role_and_label(Role::Label, "Alpha")
        .click_secondary();
    harness.run();

    harness.get_by_role_and_label(Role::Button, "Add sub-item");
    harness.get_by_role_and_label(Role::Button, "Delete");
    assert!(harness.query_by_label("Move to").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_picked_under_move_to_by_keyboard_closes_the_whole_menu() {
    let dir = temp_dir("ui-menu-move-keyboard");
    let mut harness = two_tabs(&dir, false);

    harness
        .get_by_role_and_label(Role::Label, "Alpha")
        .click_secondary();
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "Move to")
        .click();
    harness.run();
    harness.get_by_role_and_label(Role::Button, "Work").focus();
    harness.key_press(Key::Space);
    harness.run();

    harness.get_by_label("Move this item to Work?");
    assert!(harness.query_by_label("Add sub-item").is_none());
    assert!(harness.query_by_label("Move to").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

// Sub-items under their parents' tags.

#[test]
fn a_sub_item_is_counted_and_listed_under_its_parents_tags() {
    let dir = temp_dir("ui-filter-sub-items");
    let contents = "Plan the trip +travel @home uuid:00000000-0000-0000-0000-00000000000a\n\
                    Book the hotel uuid:00000000-0000-0000-0000-00000000000b \
                    sub:00000000-0000-0000-0000-00000000000a\n\
                    Ask about breakfast @phone sub:00000000-0000-0000-0000-00000000000b\n\
                    Water the plants @phone\n";
    let mut harness = harness(&dir, contents, |_| {});
    assert_eq!(tag_rows(&harness), ["+travel 3", "@home 3", "@phone 2"]);

    harness.get_by_label("+travel").click();
    harness.run();
    assert_eq!(
        rows(&harness),
        ["Plan the trip", "Book the hotel", "Ask about breakfast"]
    );
    harness.get_by_label("+travel").click();
    harness.run();
    assert_eq!(rows(&harness).len(), 4);

    // Two tags from different levels.
    harness.get_by_label("+travel").click();
    harness.run();
    harness.get_by_label("@phone").click();
    harness.run();
    assert_eq!(rows(&harness), ["Ask about breakfast"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_hidden_done_parent_still_passes_its_tags_to_the_sub_item() {
    let dir = temp_dir("ui-filter-done-parent");
    let contents = "x 2026-01-01 Plan the trip +travel uuid:00000000-0000-0000-0000-00000000000a\n\
                    Book the hotel sub:00000000-0000-0000-0000-00000000000a\n\
                    Water the plants\n";
    let mut harness = harness(&dir, contents, |_| {});
    assert_eq!(tag_rows(&harness), ["+travel 1"]);

    harness.get_by_label("+travel").click();
    harness.run();
    assert_eq!(rows(&harness), ["Book the hotel"]);
    let _ = std::fs::remove_dir_all(dir);
}

// Collapsing sub-items.

const COLLAPSE_FILE: &str = "Root uuid:00000000-0000-0000-0000-00000000000a\n\
     Child uuid:00000000-0000-0000-0000-00000000000b sub:00000000-0000-0000-0000-00000000000a\n\
     Grandchild sub:00000000-0000-0000-0000-00000000000b\n";

fn press(harness: &mut Harness<'_, App>, button: &str) {
    harness.get_by_role_and_label(Role::Button, button).click();
    harness.run();
}

#[test]
fn the_arrow_collapses_and_expands_at_every_level_and_writes_nothing() {
    let dir = temp_dir("ui-collapse");
    let mut harness = harness(&dir, COLLAPSE_FILE, |_| {});
    let todo = std::fs::read(dir.join("todo.txt")).unwrap();
    let config = std::fs::read(dir.join("config.toml")).unwrap();
    assert_eq!(rows(&harness), ["Root", "Child", "Grandchild"]);

    press(&mut harness, "Collapse Child");
    assert_eq!(rows(&harness), ["Root", "Child"]);
    harness.get_by_role_and_label(Role::Button, "Expand Child");

    press(&mut harness, "Collapse Root");
    assert_eq!(rows(&harness), ["Root"]);
    press(&mut harness, "Expand Root");
    assert_eq!(rows(&harness), ["Root", "Child"]);
    press(&mut harness, "Expand Child");
    assert_eq!(rows(&harness), ["Root", "Child", "Grandchild"]);

    assert_eq!(std::fs::read(dir.join("todo.txt")).unwrap(), todo);
    assert_eq!(std::fs::read(dir.join("config.toml")).unwrap(), config);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_parents_arrow_is_a_column_left_of_its_checkbox_and_a_leaf_has_none() {
    let dir = temp_dir("ui-collapse-column");
    let harness = harness(&dir, COLLAPSE_FILE, |_| {});
    let arrow = |name: &str| {
        let node = harness.get_by_role_and_label(Role::Button, name);
        node.rect().center().x
    };
    let checkbox = |name: &str| {
        let node = harness.get_by_role_and_label(Role::CheckBox, name);
        node.rect().center().x
    };

    assert!((arrow("Collapse Root") + 24.0 - checkbox("Root")).abs() < 0.5);
    assert!((arrow("Collapse Child") + 24.0 - checkbox("Child")).abs() < 0.5);
    // A sub-item's arrow is in its parent's checkbox column.
    assert!((arrow("Collapse Child") - checkbox("Root")).abs() < 0.5);
    assert!(harness.query_by_label("Collapse Grandchild").is_none());
    assert!(harness.query_by_label("Expand Grandchild").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_focused_arrow_collapses_with_space() {
    let dir = temp_dir("ui-collapse-space");
    let mut harness = harness(&dir, COLLAPSE_FILE, |_| {});

    harness
        .get_by_role_and_label(Role::Button, "Collapse Root")
        .focus();
    harness.key_press(Key::Space);
    harness.run();

    assert_eq!(rows(&harness), ["Root"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn add_sub_item_on_a_collapsed_item_expands_it() {
    let dir = temp_dir("ui-collapse-add");
    let mut harness = harness(&dir, COLLAPSE_FILE, |_| {});
    press(&mut harness, "Collapse Root");
    assert_eq!(rows(&harness), ["Root"]);

    add_sub_item_from_menu(&mut harness, "Root");
    assert_eq!(rows(&harness), ["Root", "Child", "Grandchild"]);
    type_in_add_row(&mut harness, "Added");

    assert_eq!(rows(&harness), ["Root", "Child", "Grandchild", "Added"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_with_a_repeated_uuid_still_collapses() {
    let dir = temp_dir("ui-collapse-broken");
    let uuid = "11111111-1111-4111-8111-111111111111";
    let contents = format!("Plan uuid:{uuid}\nChild sub:{uuid}\nCopy uuid:{uuid}\n");
    let mut harness = harness(&dir, &contents, |_| {});
    assert_eq!(rows(&harness), ["Plan", "Child", "Copy"]);

    press(&mut harness, "Collapse Plan");

    assert_eq!(rows(&harness), ["Plan", "Copy"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_arrow_and_the_checkbox_beside_it_each_keep_their_click() {
    let dir = temp_dir("ui-collapse-neighbours");
    let mut harness = harness(&dir, COLLAPSE_FILE, |_| {});

    press(&mut harness, "Collapse Child");
    harness
        .get_by_role_and_label(Role::CheckBox, "Child")
        .click();
    harness.run();

    // The checkbox asked to complete the item and its hidden sub-item; the arrow was not pressed.
    harness.get_by_label("Complete this item and its 1 open sub-item?");
    harness.get_by_role_and_label(Role::Button, "Expand Child");
    let _ = std::fs::remove_dir_all(dir);
}
