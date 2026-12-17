use super::support_tests::*;
use super::*;
use egui::{Key, accesskit::Role};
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

const NARROW: egui::Vec2 = egui::vec2(360.0, 650.0);

fn narrow(dir: &Path, config: impl FnOnce(&mut AppConfig)) -> Harness<'static, App> {
    harness_in(dir, TAGGED, closed_url(), NARROW, config)
}

/// A click on the window at `pos`, which no widget needs to be at.
fn click_at(harness: &Harness<'_, App>, pos: egui::Pos2) {
    harness.hover_at(pos);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
}

/// Opens the sidebar of a narrow window from the title bar.
fn open_sidebar(harness: &mut Harness<'_, App>) {
    harness.get_by_label("Show sidebar").click();
    harness.run();
    harness.get_by_label("Total items: 3");
}

#[test]
fn a_narrow_window_starts_with_the_sidebar_hidden_and_the_list_fills_it() {
    let dir = temp_dir("ui-narrow-start");
    let harness = narrow(&dir, |config| config.sidebar_hidden = false);

    assert!(harness.query_by_label("Total items: 3").is_none());
    // Where a wide window with the sidebar hidden puts it.
    let wide_dir = temp_dir("ui-narrow-start-wide");
    let wide = self::harness(&wide_dir, TAGGED, |config| config.sidebar_hidden = true);
    assert_eq!(list_left(&harness), list_left(&wide));
    let _ = std::fs::remove_dir_all(wide_dir);
    harness.get_by_label("Show sidebar");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_sidebar_opens_over_the_list_without_moving_it() {
    let dir = temp_dir("ui-narrow-open");
    let mut harness = narrow(&dir, |_| {});
    let before = list_left(&harness);

    open_sidebar(&mut harness);
    assert_eq!(list_left(&harness), before);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_tag_a_view_setting_and_clear_filter_close_the_sidebar_and_a_section_header_does_not() {
    let dir = temp_dir("ui-narrow-choose");
    let mut harness = narrow(&dir, |_| {});

    open_sidebar(&mut harness);
    harness.get_by_label("+home").click();
    harness.run();
    assert!(harness.query_by_label("Total items: 3").is_none());
    assert_eq!(rows(&harness), ["Fix the fence"]);

    open_sidebar(&mut harness);
    harness.get_by_label("Clear filter (1)").click();
    harness.run();
    assert!(harness.query_by_label("Total items: 3").is_none());
    assert_eq!(rows(&harness).len(), 3);

    open_sidebar(&mut harness);
    harness.get_by_label("Reverse sort order").click();
    harness.run();
    assert!(harness.query_by_label("Total items: 3").is_none());

    open_sidebar(&mut harness);
    harness.get_by_label("Projects").click();
    harness.run();
    harness.get_by_label("Total items: 3");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn escape_and_a_click_outside_close_the_sidebar() {
    let dir = temp_dir("ui-narrow-close");
    let mut harness = narrow(&dir, |_| {});

    open_sidebar(&mut harness);
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.query_by_label("Total items: 3").is_none());

    open_sidebar(&mut harness);
    click_at(&harness, egui::pos2(320.0, 600.0));
    harness.run();
    assert!(harness.query_by_label("Total items: 3").is_none());
    assert_eq!(rows(&harness).len(), 3);

    // The shaded button closes it too.
    open_sidebar(&mut harness);
    harness.get_by_label("Hide sidebar").click();
    harness.run();
    assert!(harness.query_by_label("Total items: 3").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn opening_and_closing_the_sidebar_leaves_the_config_file_alone() {
    let dir = temp_dir("ui-narrow-config");
    let mut harness = narrow(&dir, |_| {});
    let before = std::fs::read(dir.join("config.toml")).unwrap();

    open_sidebar(&mut harness);
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(std::fs::read(dir.join("config.toml")).unwrap(), before);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn settings_opened_with_its_shortcut_close_the_sidebar() {
    let dir = temp_dir("ui-narrow-settings");
    let mut harness = narrow(&dir, |_| {});

    open_sidebar(&mut harness);
    harness.key_combination_modifiers(egui::Modifiers::COMMAND, &[Key::Comma]);
    harness.run();
    harness.get_by_label("Settings");
    assert!(!harness.state().sidebar_open);
    assert!(harness.query_by_label("Total items: 3").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_open_sidebar_does_not_come_back_after_the_window_crosses_the_limit() {
    let dir = temp_dir("ui-narrow-cross");
    let mut harness = narrow(&dir, |_| {});

    open_sidebar(&mut harness);
    harness.set_size(WIDE);
    harness.run();
    harness.get_by_label("Total items: 3");
    assert!(!harness.state().sidebar_open);
    assert!(!harness.state().config.sidebar_hidden);

    harness.set_size(NARROW);
    harness.run();
    assert!(harness.query_by_label("Total items: 3").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(feature = "update-check")]
#[test]
fn the_open_sidebar_starts_below_the_update_notice_and_ends_inside_the_window() {
    let dir = temp_dir("ui-narrow-notice");
    let (url, server) = serve_release("999.0.0");
    let mut harness = harness_in(&dir, TAGGED, url, NARROW, |config| {
        config.check_for_updates = true;
    });
    harness.state_mut().updates.set(true, Instant::now());
    wait_for_notice(&mut harness);
    server.join().unwrap();
    harness.run();
    let notice = harness.get_by_label_contains("is available").rect();

    open_sidebar(&mut harness);
    let total = harness.get_by_label("Total items: 3").rect();
    assert!(total.min.y > notice.max.y);
    assert!(total.max.y <= NARROW.y);
    let path = harness.get_by_label_contains("ui-narrow-notice").rect();
    assert!(path.min.y > notice.max.y);
    let _ = std::fs::remove_dir_all(dir);
}
