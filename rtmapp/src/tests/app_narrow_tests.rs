//! The app in a window 360 px wide, the narrowest it supports: everything stays inside it.

use super::support_tests::*;
use super::*;
use crate::fixtures::each_interface;
use egui::Key;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rstest::rstest;
use rstest_reuse::apply;

const ERROR: &str = "Could not push to origin: the remote rejected the update because the branch \
                     is protected and needs a pull request first";

/// Whether the node named `label` lies within the window.
fn inside(harness: &Harness<'_, App>, label: &str) -> bool {
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, harness.ctx.content_rect().size());
    window
        .expand(0.5)
        .contains_rect(harness.get_by_label(label).rect())
}

/// Sets the mode, then waits for what a phone checks when it first is one.
fn set_mobile(harness: &mut Harness<'_, App>, mobile: bool) {
    harness.state_mut().mobile = mobile;
    harness.step();
    settle(harness);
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

#[apply(each_interface)]
fn the_title_bar_keeps_its_buttons_beside_the_file_name(mobile: bool) {
    let dir = remote_and_clones("ui-narrow-title", "Alpha\n");
    let mut harness = synced_harness_in(&dir, NARROW);
    set_mobile(&mut harness, mobile);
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
fn a_phone_shows_a_sync_error_whole_below_the_title_bar() {
    let dir = remote_and_clones("ui-narrow-phone-error", "Alpha\n");
    let mut harness = with_error(&dir, NARROW);
    set_mobile(&mut harness, true);

    let sync = harness.get_by_label("Sync now").rect();
    let status = harness.get_by_label(ERROR).rect();
    assert!(status.min.y >= sync.max.y, "{status:?} {sync:?}");
    assert!(
        status.min.x >= 0.0 && status.max.x <= NARROW.x,
        "{status:?}"
    );
    // Wrapped, not cut to one line.
    assert!(status.height() > 2.0 * 12.6, "{status:?}");

    // A failure that arrives while an item is typed takes no focus away.
    harness.state_mut().repos[0].status = None;
    harness.run();
    harness.get_by_role(Role::TextInput).focus();
    harness.run();
    harness.state_mut().repos[0].status = Some(ERROR.to_owned());
    harness.run();
    assert!(
        harness
            .get_by_role(Role::TextInput)
            .accesskit_node()
            .is_focused()
    );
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

#[apply(each_interface)]
fn without_sync_the_file_name_is_the_title(mobile: bool) {
    let dir = temp_dir("ui-narrow-title-alone");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});
    set_mobile(&mut harness, mobile);

    title(&harness, "todo.txt");
    for button in ["Menu", "Show sidebar", "Open files: 1"] {
        assert!(inside(&harness, button), "{button}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_interface)]
fn without_a_file_the_apps_title_stands_beside_the_count(mobile: bool) {
    let dir = temp_dir("ui-narrow-title-none");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |config| {
        config.file_name = None;
    });
    set_mobile(&mut harness, mobile);

    let title = ["Rusty Todo.txt Manager", "RTM"]
        .into_iter()
        .find(|title| harness.query_by_label(title).is_some())
        .unwrap();
    assert!(inside(&harness, title));
    assert!(inside(&harness, "Open files: 0"));
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(feature = "update-check")]
#[apply(each_interface)]
fn the_update_notice_wraps_its_text_and_keeps_its_buttons(mobile: bool) {
    let dir = temp_dir("ui-narrow-notice-wrap");
    let (url, server) = serve_release("999.0.0");
    let mut harness = harness_in(&dir, "Alpha\n", url, NARROW, |config| {
        config.check_for_updates = true;
    });
    set_mobile(&mut harness, mobile);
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

#[apply(each_interface)]
fn a_dialog_taller_than_the_window_scrolls_to_save(mobile: bool) {
    let dir = temp_dir("ui-low-edit-scroll");
    let mut harness = low_editor(&dir);
    set_mobile(&mut harness, mobile);
    assert!(harness.get_by_label("Save").rect().max.y > LOW.y);

    scroll_dialog(&mut harness, 20.0);
    assert!(inside(&harness, "Save"));
    harness.get_by_label("Save").click();
    harness.run();
    assert!(harness.query_by_label("Edit Item").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_interface)]
fn tab_reaches_every_field_and_save_of_the_edit_dialog_and_saves(mobile: bool) {
    let dir = temp_dir("ui-low-edit-tab");
    let mut harness = low_editor(&dir);
    set_mobile(&mut harness, mobile);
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

#[apply(each_interface)]
fn a_move_through_the_priority_list_does_not_scroll_the_dialog(mobile: bool) {
    let dir = temp_dir("ui-low-edit-priority");
    let mut harness = low_editor(&dir);
    set_mobile(&mut harness, mobile);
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

#[apply(each_interface)]
fn the_edit_dialog_and_its_questions_fit_a_narrow_window(mobile: bool) {
    let dir = temp_dir("ui-narrow-edit");
    let mut harness = two_tabs_in(&dir, NARROW, false);
    set_mobile(&mut harness, mobile);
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

#[apply(each_interface)]
fn the_calendar_fits_a_narrow_window(mobile: bool, #[values("Due Date", "Threshold")] field: &str) {
    let dir = temp_dir("ui-narrow-calendar");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});
    set_mobile(&mut harness, mobile);
    edit_row(&mut harness, "Alpha");
    let dialog = floating_inside(&harness);

    harness
        .get_by_role_and_label(Role::TextInput, field)
        .click();
    harness.run();
    // The dialog and the calendar.
    assert_eq!(floating_inside(&harness), dialog + 1);
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(floating_inside(&harness), dialog);
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_interface)]
fn the_priority_list_fits_a_narrow_window(mobile: bool) {
    let dir = temp_dir("ui-narrow-priority");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});
    set_mobile(&mut harness, mobile);
    edit_row(&mut harness, "Alpha");
    let dialog = floating_inside(&harness);

    harness
        .get_by_role_and_label(Role::ComboBox, "Priority")
        .click();
    harness.run();
    assert_eq!(floating_inside(&harness), dialog + 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_interface)]
fn settings_and_the_archive_settings_fit_a_narrow_window(mobile: bool) {
    let dir = temp_dir("ui-narrow-settings-fit");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});
    set_mobile(&mut harness, mobile);
    // On a phone the dialog also holds the commit identity.
    harness.state_mut().own_identity = mobile;
    harness.state_mut().identity = Some(None);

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

#[apply(each_interface)]
fn about_and_the_vcs_question_fit_a_narrow_window(mobile: bool) {
    let dir = temp_dir("ui-narrow-about");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});
    set_mobile(&mut harness, mobile);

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
fn a_repositorys_section_fits_a_narrow_window() {
    let dir = temp_dir("ui-narrow-repo");
    let repo = "a long repository name ".repeat(4).trim().to_owned();
    let url = format!("https://example.com/{}.git", "a-long-path/".repeat(8));
    let long = format!("{}.txt", "a long file name ".repeat(6));
    std::fs::create_dir_all(dir.join("repos").join(&repo)).unwrap();
    std::fs::write(dir.join("repos").join(&repo).join(&long), "").unwrap();
    let entry_of_repo = crate::config::RepoEntry {
        name: repo.clone(),
        url: url.clone(),
    };
    let mut missing = entry_of_repo.clone();
    missing.name = "gone".to_owned();
    missing.url = "https://example.com/gone.git".to_owned();
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |config| {
        config.repos = vec![entry_of_repo, missing]
    });
    harness.state_mut().mobile = true;
    open_menu(&mut harness);
    entry(&harness, "Files…").click();
    harness.run();

    controls_across(&harness);
    floating_inside(&harness);
    for label in [&repo, &url, &long] {
        assert!(inside(&harness, label), "{label}");
    }
    // The dialog is taller than the window and scrolls to its end.
    harness.get_by_label("Done").scroll_to_me();
    harness.run();
    for label in ["Remove repository gone", "Add repository…", "Done"] {
        assert!(inside(&harness, label), "{label}");
    }

    // The question about a removal of a file, with long names.
    let form = harness.state_mut().file_list.as_mut().unwrap();
    form.removing = Some(crate::files::Removal::File {
        repo: Some(repo.clone()),
        name: long.clone(),
        archive: Some(long.clone()),
    });
    harness.run();
    controls_across(&harness);
    floating_inside(&harness);
    for label in ["Cancel", "Remove"] {
        assert!(inside(&harness, label), "{label}");
    }

    // The question about a removal, with its longest warning.
    let form = harness.state_mut().file_list.as_mut().unwrap();
    form.removing = Some(crate::files::Removal::Repository {
        name: repo.clone(),
        url: url.clone(),
        unpushed: Some(Err("a long reason ".repeat(8))),
    });
    harness.run();
    controls_across(&harness);
    floating_inside(&harness);
    for label in [&url, "Cancel", "Remove"] {
        assert!(inside(&harness, label), "{label}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_interface)]
fn the_discard_button_and_its_question_fit_a_narrow_window(mobile: bool) {
    let dir = temp_dir("ui-narrow-discard");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});
    harness.state_mut().mobile = mobile;
    close_by_conflict(harness.state_mut(), rtmsync::Vcs::Git);
    harness.run();
    assert!(inside(&harness, "Discard local changes…"));

    let path = harness.state().files[0].path.clone();
    harness.state_mut().confirm_discard = Some(path);
    harness.run();
    floating_inside(&harness);
    for button in ["Discard", "Cancel"] {
        assert!(inside(&harness, button), "{button}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::without_a_default(None)]
#[case::with_a_long_default(Some("a long commit name "))]
fn the_setup_form_fits_a_narrow_window(#[case] default: Option<&str>) {
    let dir = temp_dir("ui-narrow-setup");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});
    let app = harness.state_mut();
    app.mobile = true;
    app.own_identity = true;
    app.identity = Some(default.map(|name| rtmsync::Identity {
        name: name.repeat(4),
        email: format!("{}@example.com", "a-long-address.".repeat(6)),
    }));
    app.file_list = Some(FilesForm::default());
    app.setup = Some(crate::repos::SetupForm {
        address: format!("https://example.com/{}.git", "a-long-path/".repeat(8)),
        name: "a long repository name ".repeat(4),
        error: Some("a long reason why it failed ".repeat(6)),
        ..Default::default()
    });
    harness.run();

    controls_across(&harness);
    floating_inside(&harness);
    for label in ["Add repository", "Clone", "Cancel"] {
        assert!(inside(&harness, label), "{label}");
    }
    let typed = harness.query_by_role_and_label(Role::TextInput, "User email");
    assert_eq!(typed.is_some(), default.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::the_setup_form(true, "Cancel")]
#[case::access(false, "Back")]
fn the_key_and_the_host_key_question_fit_a_narrow_window(#[case] setup: bool, #[case] last: &str) {
    let dir = temp_dir("ui-narrow-key");
    let creds = dir.join("creds");
    let host = "a-long-host-name.".repeat(5) + "example.com";
    let print = format!("SHA256:{}", "a".repeat(43));
    std::fs::create_dir_all(&creds).unwrap();
    std::fs::write(creds.join("known_hosts"), format!("{host} SHA256:old\n")).unwrap();
    let phone = crate::access::support_tests::Phone::default();
    phone.make_store(&creds);
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});
    let url = format!("git@{host}:{}.git", "a-long-path/".repeat(8));
    let key = rtmsync::HostKey {
        host,
        fingerprint: print.clone(),
    };
    let name = "a long repository name ".repeat(4).trim().to_owned();
    let app = harness.state_mut();
    app.mobile = true;
    app.identity = Some(None);
    app.access = Some(phone.lock(&creds));
    app.config.repos = vec![crate::config::RepoEntry {
        name: name.clone(),
        url: url.clone(),
    }];
    app.host_keys.insert(name.clone(), key.clone());
    app.file_list = Some(FilesForm::default());
    app.read_files();
    if setup {
        app.setup = Some(crate::repos::SetupForm {
            address: url,
            host_key: Some(key),
            ..Default::default()
        });
    } else {
        app.file_list.as_mut().unwrap().access = Some(name);
    }
    harness.run();

    controls_across(&harness);
    floating_inside(&harness);
    // The dialog is taller than the window and scrolls to its end.
    harness.get_by_label(last).scroll_to_me();
    harness.run();
    for label in ["Trust the new key", last] {
        assert!(inside(&harness, label), "{label}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::the_setup_form(true, "Cancel")]
#[case::access(false, "Back")]
fn the_token_fields_fit_a_narrow_window(#[case] setup: bool, #[case] last: &str) {
    let dir = temp_dir("ui-narrow-token");
    let creds = dir.join("creds");
    let phone = crate::access::support_tests::Phone::default();
    phone.make_store(&creds);
    let access = phone.lock(&creds);
    access.open(false).unwrap();
    access.poll();
    let name = "a long repository name ".repeat(4).trim().to_owned();
    let url = format!("https://example.com/{}.git", "a-long-path/".repeat(8));
    let token = crate::creds::Token {
        url: url.clone(),
        user: String::new(),
        secret: crate::creds::Secret("s3cret".to_owned()),
    };
    access.save_token(&name, token).unwrap();
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});
    let app = harness.state_mut();
    app.mobile = true;
    app.identity = Some(None);
    app.access = Some(access);
    app.config.repos = vec![crate::config::RepoEntry {
        name: name.clone(),
        url: url.clone(),
    }];
    app.file_list = Some(FilesForm::default());
    app.read_files();
    if setup {
        app.setup = Some(crate::repos::SetupForm {
            address: url,
            ..Default::default()
        });
    } else {
        app.file_list.as_mut().unwrap().access = Some(name);
    }
    harness.run();

    controls_across(&harness);
    floating_inside(&harness);
    // The dialog is taller than the window and scrolls to its end.
    harness.get_by_label(last).scroll_to_me();
    harness.run();
    assert!(inside(&harness, last), "{last}");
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

#[apply(each_interface)]
fn a_long_file_name_fits_the_title_the_chooser_its_menu_and_the_close_question(mobile: bool) {
    let dir = temp_dir("ui-narrow-chooser");
    let long = "a long tab name ".repeat(6);
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |config| {
        let todo = config.file_name.clone().unwrap();
        config.add_file(&todo);
        config.files[0].name = Some(long.clone());
    });
    set_mobile(&mut harness, mobile);
    let count = harness.get_by_label("Open files: 1").rect();
    assert!(title(&harness, &long).max.x <= count.min.x);

    open_chooser(&mut harness);
    controls_across(&harness);
    floating_inside(&harness);
    let buttons: &[&str] = if mobile {
        &["Files…", "Done"]
    } else {
        &["New File…", "Load File…", "Done"]
    };
    for button in buttons {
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
