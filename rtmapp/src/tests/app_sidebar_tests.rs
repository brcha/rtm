use super::support_tests::*;
use super::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

const TAGGED: &str = "Write the report +work @office\nCall the client +work @phone\n\
                      Fix the fence +home @phone\n";

/// The left edge of the first row's checkbox.
fn list_left(harness: &Harness<'_, App>) -> f32 {
    harness
        .get_by_role_and_label(Role::CheckBox, "Write the report")
        .rect()
        .min
        .x
}

#[test]
fn the_title_bar_button_hides_and_shows_the_sidebar() {
    let dir = temp_dir("ui-sidebar-button");
    let mut harness = harness(&dir, TAGGED, |_| {});
    harness.get_by_label("Total items: 3");
    let beside = list_left(&harness);

    harness.get_by_label("Hide sidebar").click();
    harness.run();
    assert!(harness.query_by_label("Total items: 3").is_none());
    assert!(list_left(&harness) < beside - 200.0);
    assert_eq!(rows(&harness).len(), 3);

    harness.get_by_label("Show sidebar").click();
    harness.run();
    harness.get_by_label("Total items: 3");
    assert_eq!(list_left(&harness), beside);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_hidden_sidebar_is_remembered_between_runs() {
    let dir = temp_dir("ui-sidebar-remembered");
    let mut harness = harness(&dir, TAGGED, |_| {});
    harness.get_by_label("Hide sidebar").click();
    harness.run();

    let saved = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert!(saved.sidebar_hidden);
    drop(harness);
    let harness = harness_at(&dir, TAGGED, closed_url(), |config| {
        config.sidebar_hidden = saved.sidebar_hidden;
    });
    assert!(harness.query_by_label("Total items: 3").is_none());
    harness.get_by_label("Show sidebar");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_selected_tag_removed_from_the_file_leaves_the_selection_while_the_sidebar_is_hidden() {
    let dir = temp_dir("ui-sidebar-prune");
    let mut harness = harness(&dir, TAGGED, |_| {});
    harness.get_by_label("+home").click();
    harness.run();
    assert_eq!(rows(&harness), ["Fix the fence"]);

    harness.get_by_label("Hide sidebar").click();
    harness.run();
    let app = harness.state_mut();
    let original = app.library().unwrap().items[2].clone();
    app.apply(Change::Delete {
        index: 2,
        original: original.clone(),
        removing: vec![original],
    });
    harness.run();

    assert!(harness.state().file().unwrap().projects.is_empty());
    assert_eq!(rows(&harness), ["Write the report", "Call the client"]);
    let _ = std::fs::remove_dir_all(dir);
}
