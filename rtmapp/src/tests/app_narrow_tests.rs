//! The app in a window 360 px wide, the narrowest it supports: everything stays inside it.

use super::support_tests::*;
use super::*;
use egui::Key;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};

const NARROW: egui::Vec2 = egui::vec2(360.0, 650.0);

const ERROR: &str = "Could not push to origin: the remote rejected the update because the branch \
                     is protected and needs a pull request first";

/// Whether the node named `label` lies within the window.
fn inside(harness: &Harness<'_, App>, label: &str) -> bool {
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, harness.ctx.content_rect().size());
    window
        .expand(0.5)
        .contains_rect(harness.get_by_label(label).rect())
}

/// The title bar of the app on a synced file, with `ERROR` as its sync line, in a window of `size`.
fn with_error(dir: &Path, size: egui::Vec2) -> Harness<'static, App> {
    let mut harness = synced_harness_in(dir, size);
    settle(&mut harness);
    harness.state_mut().repos[0].status = Some(ERROR.to_owned());
    harness.run();
    harness
}

/// The title that names the shown file, a label.
fn title(harness: &Harness<'_, App>, name: &str) -> egui::Rect {
    harness.get_by_role_and_label(Role::Label, name).rect()
}

#[test]
fn the_title_bar_keeps_its_buttons_beside_the_file_name() {
    let dir = remote_and_clones("ui-narrow-title", "Alpha\n");
    let mut harness = synced_harness_in(&dir, NARROW);
    settle(&mut harness);

    for button in ["Menu", "Show sidebar", "Sync now", "Open files: 1"] {
        assert!(inside(&harness, button), "{button}");
    }
    let sync = harness.get_by_label("Sync now").rect();
    let count = harness.get_by_label("Open files: 1").rect();
    assert!(count.min.x >= sync.max.x, "{count:?} {sync:?}");
    assert!(title(&harness, "todo.txt").max.x <= sync.min.x);
    assert!(harness.query_by_label("Rusty Todo.txt Manager").is_none());
    assert!(harness.query_by_label("RTM").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_long_sync_error_covers_neither_the_title_nor_a_button() {
    let dir = remote_and_clones("ui-narrow-error", "Alpha\n");
    let mut harness = with_error(&dir, NARROW);
    let long = "a long tab name ".repeat(6);
    harness.state_mut().files[0].name = long.clone();
    harness.run();

    // The name keeps its room, and the status is cut to the rest.
    let title = title(&harness, &long);
    assert!(title.width() > 60.0 && title.width() <= 80.5, "{title:?}");
    let sync = harness.get_by_label("Sync now").rect();
    let status = harness.get_by_label_contains("Could not push").rect();
    assert!(status.width() > 24.0, "{status:?}");
    assert!(status.min.x >= title.max.x, "{status:?} {title:?}");
    assert!(status.max.x <= sync.min.x, "{status:?} {sync:?}");
    assert!(inside(&harness, "Sync now"));
    assert!(inside(&harness, "Open files: 1"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_wide_window_keeps_the_full_title_with_the_same_error() {
    let dir = remote_and_clones("ui-wide-error", "Alpha\n");
    let harness = with_error(&dir, WIDE);

    let title = harness.get_by_label("Rusty Todo.txt Manager").rect();
    let sync = harness.get_by_label("Sync now").rect();
    let status = harness.get_by_label_contains("Could not push").rect();
    assert!(harness.query_by_label("RTM").is_none());
    assert!(status.min.x >= title.max.x);
    assert!(status.max.x <= sync.min.x);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn without_sync_the_file_name_is_the_title() {
    let dir = temp_dir("ui-narrow-title-alone");
    let harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});

    title(&harness, "todo.txt");
    for button in ["Menu", "Show sidebar", "Open files: 1"] {
        assert!(inside(&harness, button), "{button}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn without_a_file_the_apps_title_stands_beside_the_count() {
    let dir = temp_dir("ui-narrow-title-none");
    let harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |config| {
        config.file_name = None;
    });

    let title = ["Rusty Todo.txt Manager", "RTM"]
        .into_iter()
        .find(|title| harness.query_by_label(title).is_some())
        .unwrap();
    assert!(inside(&harness, title));
    assert!(inside(&harness, "Open files: 0"));
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(feature = "update-check")]
#[test]
fn the_update_notice_wraps_its_text_and_keeps_its_buttons() {
    let dir = temp_dir("ui-narrow-notice-wrap");
    let (url, server) = serve_release("999.0.0");
    let mut harness = harness_in(&dir, "Alpha\n", url, NARROW, |config| {
        config.check_for_updates = true;
    });
    harness.state_mut().updates.set(true, Instant::now());
    wait_for_notice(&mut harness);
    server.join().unwrap();
    harness.run();

    let text = harness.get_by_label(NOTICE).rect();
    let download = harness.get_by_label("Download").rect();
    assert!(inside(&harness, NOTICE));
    assert!(inside(&harness, "Download"));
    assert!(inside(&harness, "Close the update notice"));
    assert!(text.max.x <= download.min.x);
    // Two lines: the text does not fit beside the buttons.
    assert!(text.height() > 20.0, "{text:?}");
    let _ = std::fs::remove_dir_all(dir);
}

// The dialogs.

const LOW: egui::Vec2 = egui::vec2(360.0, 400.0);

/// The edit dialog on "Alpha" in a window 360 x 400 px.
fn low_editor(dir: &Path) -> Harness<'static, App> {
    let mut harness = harness_in(dir, "Alpha\n", closed_url(), LOW, |_| {});
    edit_row(&mut harness, "Alpha");
    harness.get_by_label("Edit Item");
    harness
}

fn scroll_dialog(harness: &mut Harness<'_, App>, lines: f32) {
    harness.hover_at(egui::pos2(180.0, 200.0));
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -lines),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
}

#[test]
fn a_dialog_taller_than_the_window_scrolls_to_save() {
    let dir = temp_dir("ui-low-edit-scroll");
    let mut harness = low_editor(&dir);
    assert!(harness.get_by_label("Save").rect().max.y > LOW.y);

    scroll_dialog(&mut harness, 20.0);
    assert!(inside(&harness, "Save"));
    harness.get_by_label("Save").click();
    harness.run();
    assert!(harness.query_by_label("Edit Item").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tab_reaches_every_field_and_save_of_the_edit_dialog_and_saves() {
    let dir = temp_dir("ui-low-edit-tab");
    let mut harness = low_editor(&dir);
    let line = harness.get_by_role_and_label(Role::TextInput, "Line");
    line.focus();
    line.type_text(" +work");
    harness.run();

    for _ in 0..30 {
        if harness.get_by_label("Save").accesskit_node().is_focused() {
            break;
        }
        harness.key_press(Key::Tab);
        harness.run();
    }
    assert!(harness.get_by_label("Save").accesskit_node().is_focused());
    assert!(inside(&harness, "Save"));
    harness.key_press(Key::Enter);
    harness.run();
    assert!(harness.query_by_label("Edit Item").is_none());
    assert_eq!(file_lines(&dir), ["Alpha +work"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_move_through_the_priority_list_does_not_scroll_the_dialog() {
    let dir = temp_dir("ui-low-edit-priority");
    let mut harness = low_editor(&dir);
    // Low enough that the entries further down the list lie below the window.
    harness.set_size(egui::vec2(360.0, 300.0));
    // The dialog settles in the second frame after a resize.
    harness.run_steps(3);
    let combo = harness.get_by_role_and_label(Role::ComboBox, "Priority");
    let before = combo.rect();
    assert!(inside(&harness, "Priority"));
    combo.click();
    harness.run();

    for _ in 0..10 {
        harness.key_press(Key::ArrowDown);
        harness.run();
    }
    let after = harness
        .get_by_role_and_label(Role::ComboBox, "Priority")
        .rect();
    assert_eq!(before, after);
    let _ = std::fs::remove_dir_all(dir);
}

/// Every control on screen lies across the window, none cut at either side.
fn controls_across(harness: &Harness<'_, App>) {
    let window = harness.ctx.content_rect();
    let controls = by().predicate(|node| {
        matches!(
            node.role(),
            Role::Button
                | Role::CheckBox
                | Role::RadioButton
                | Role::TextInput
                | Role::ComboBox
                | Role::SpinButton
        )
    });
    for node in harness.query_all(controls) {
        let rect = node.rect();
        let label = node.accesskit_node().label();
        assert!(
            rect.min.x >= window.min.x - 0.5 && rect.max.x <= window.max.x + 0.5,
            "{label:?} {rect:?}"
        );
    }
}

/// Every dialog and popup shown lies within the window.
fn floating_inside(harness: &Harness<'_, App>) -> usize {
    let window = harness.ctx.content_rect();
    let layers = harness.ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|layer| layer.order == egui::Order::Foreground)
            .filter_map(|layer| Some((layer, m.area_rect(layer.id)?)))
            .collect::<Vec<_>>()
    });
    assert!(!layers.is_empty());
    for (layer, rect) in &layers {
        assert!(
            window.expand(0.5).contains_rect(*rect),
            "{layer:?} {rect:?}"
        );
    }
    layers.len()
}

#[test]
fn the_edit_dialog_and_its_questions_fit_a_narrow_window() {
    let dir = temp_dir("ui-narrow-edit");
    let mut harness = two_tabs_in(&dir, NARROW, false);
    edit_row(&mut harness, "Alpha");
    controls_across(&harness);
    floating_inside(&harness);
    assert!(inside(&harness, "Save"));
    // The trash button and Move to stand in a row above Save and Cancel.
    let save = harness.get_by_label("Save").rect();
    assert!(harness.get_by_label("Delete item").rect().max.y <= save.min.y);
    assert!(harness.get_by_label("Move to…").rect().max.y <= save.min.y);

    harness.get_by_label("Delete item").click();
    harness.run();
    harness.get_by_label("Delete this item?");
    controls_across(&harness);
    assert!(inside(&harness, "Delete"));
    harness.get_by_label("Keep").click();
    harness.run();

    harness.get_by_label("Move to…").click();
    harness.run();
    floating_inside(&harness);
    harness.get_by_role_and_label(Role::Button, "Work").click();
    harness.run();
    harness.get_by_label("Move this item to Work?");
    controls_across(&harness);
    assert!(inside(&harness, "Move"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_calendar_and_the_priority_list_fit_a_narrow_window() {
    let dir = temp_dir("ui-narrow-popups");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});
    edit_row(&mut harness, "Alpha");
    let dialog = floating_inside(&harness);

    for field in ["Due Date", "Threshold"] {
        harness
            .get_by_role_and_label(Role::TextInput, field)
            .click();
        harness.run();
        // The dialog and the calendar.
        assert_eq!(floating_inside(&harness), dialog + 1, "{field}");
        harness.key_press(Key::Escape);
        harness.run();
        assert_eq!(floating_inside(&harness), dialog, "{field}");
    }
    harness
        .get_by_role_and_label(Role::ComboBox, "Priority")
        .click();
    harness.run();
    assert_eq!(floating_inside(&harness), dialog + 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn settings_and_the_archive_settings_fit_a_narrow_window() {
    let dir = temp_dir("ui-narrow-settings-fit");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});

    open_settings(&mut harness);
    controls_across(&harness);
    floating_inside(&harness);
    harness.key_press(Key::Escape);
    harness.run();

    open_chooser(&mut harness);
    pick_from_row_menu(&mut harness, "todo.txt", "Archive Settings…");
    controls_across(&harness);
    floating_inside(&harness);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn about_and_the_vcs_question_fit_a_narrow_window() {
    let dir = temp_dir("ui-narrow-about");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});

    open_menu(&mut harness);
    entry(&harness, "About").click();
    harness.run();
    harness.get_by_label("Close");
    controls_across(&harness);
    floating_inside(&harness);
    harness.get_by_label("Close").click();
    harness.run();

    let file = harness.state_mut().file_mut().unwrap();
    file.choose_vcs = Some(vec![rtmsync::Vcs::Git, rtmsync::Vcs::Pijul]);
    harness.run();
    harness.get_by_label("Git or Pijul?");
    controls_across(&harness);
    floating_inside(&harness);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_cross_of_the_pick_line_lies_inside_the_window_for_a_long_description() {
    let dir = temp_dir("ui-narrow-pick");
    let long = "Write a very long description that does not fit on a line of a window 360 px wide";
    let mut harness = harness_in(
        &dir,
        &format!("{long}\nOther\n"),
        closed_url(),
        NARROW,
        |_| {},
    );

    harness
        .get_by_role_and_label(Role::Label, long)
        .click_secondary();
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "Make sub-item of…")
        .click();
    harness.run();

    assert!(inside(&harness, "Stop picking a parent"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_files_dialog_fits_a_narrow_window() {
    let dir = temp_dir("ui-narrow-files");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});
    harness.state_mut().mobile = true;
    let long = format!("{}.txt", "a long file name ".repeat(6));
    std::fs::create_dir(dir.join("files")).unwrap();
    std::fs::write(dir.join("files").join(&long), "").unwrap();
    open_menu(&mut harness);
    entry(&harness, "Files…").click();
    harness.run();

    harness.get_by_role_and_label(Role::TextInput, "File name");
    controls_across(&harness);
    floating_inside(&harness);
    for button in ["Create", "Done"] {
        assert!(inside(&harness, button), "{button}");
    }
    assert!(inside(&harness, &long));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_question_about_removing_a_long_name_fits_a_narrow_window() {
    let dir = temp_dir("ui-narrow-remove");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});
    harness.state_mut().mobile = true;
    let long = format!("{}.txt", "a long file name ".repeat(6));
    std::fs::create_dir(dir.join("files")).unwrap();
    std::fs::write(dir.join("files").join(&long), "").unwrap();
    std::fs::write(
        dir.join("files").join(long.replace(".txt", ".done.txt")),
        "",
    )
    .unwrap();
    open_menu(&mut harness);
    entry(&harness, "Files…").click();
    harness.run();
    // The row's own button stands beside the name, inside the window.
    controls_across(&harness);
    harness
        .get_by_role_and_label(Role::Button, &format!("Remove {long}"))
        .click();
    harness.run();

    harness.get_by_label(&format!("Remove {long}?"));
    controls_across(&harness);
    floating_inside(&harness);
    for button in ["Remove", "Cancel"] {
        assert!(inside(&harness, button), "{button}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_long_file_name_fits_the_title_the_chooser_its_menu_and_the_close_question() {
    let dir = temp_dir("ui-narrow-chooser");
    let long = "a long tab name ".repeat(6);
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |config| {
        let todo = config.file_name.clone().unwrap();
        config.add_file(&todo);
        config.files[0].name = Some(long.clone());
    });
    let count = harness.get_by_label("Open files: 1").rect();
    assert!(title(&harness, &long).max.x <= count.min.x);

    open_chooser(&mut harness);
    controls_across(&harness);
    floating_inside(&harness);
    for button in ["New File…", "Load File…", "Done"] {
        assert!(inside(&harness, button), "{button}");
    }
    harness
        .get_by_role_and_label(Role::Button, &format!("Tab menu of {long}"))
        .click();
    harness.run();
    assert_eq!(floating_inside(&harness), 2);
    controls_across(&harness);
    harness.key_press(Key::Escape);
    harness.run();

    close_row(&mut harness, &long);
    harness.get_by_label(&format!("Close {long}?"));
    controls_across(&harness);
    floating_inside(&harness);
    assert!(inside(&harness, "Close tab"));
    let _ = std::fs::remove_dir_all(dir);
}
