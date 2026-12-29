use super::support_tests::*;
use super::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

#[test]
fn saving_settings_writes_the_config_and_closes_the_dialog() {
    let dir = temp_dir("settings save");
    let mut app = app_with(&dir, "Alpha\n");
    app.settings = Some(SettingsForm {
        theme: egui::ThemePreference::System,
        sync: false,
        interval: 30,
        auto_archive: false,
        archive_days: 30,
        check_for_updates: true,
        beta: false,
        identity: None,
    });
    app.save_settings();
    assert!(app.settings.is_none());
    let saved = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert!(!saved.sync);
    assert_eq!(saved.sync_interval_minutes, 30);
    // `sync` changed, so sync restarts once the worker is idle.
    assert!(app.reconnect);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn saving_unchanged_sync_does_not_reconnect() {
    let dir = temp_dir("settings same sync");
    let mut app = app_with(&dir, "Alpha\n");
    app.settings = Some(SettingsForm::new(&app.config));
    app.save_settings();
    assert!(!app.reconnect);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn shortcuts_are_inactive_while_a_modal_is_open() {
    let dir = temp_dir("settings modal");
    let mut app = app_with(&dir, "Alpha\n");
    assert!(!app.modal_open());
    app.open_editor(0);
    assert!(app.modal_open());
    app.editing = None;
    app.settings = Some(SettingsForm::new(&app.config));
    assert!(app.modal_open());
    let _ = std::fs::remove_dir_all(dir);
}

fn open_from_menu(harness: &mut Harness<'_, App>) {
    open_menu(harness);
    entry(harness, "Settings…").click();
    harness.run_steps(2);
}

#[test]
fn settings_shows_the_commit_identity_only_where_the_app_keeps_it() {
    let dir = temp_dir("ui-settings-identity");
    let mut harness = harness(&dir, "Alpha\n", |_| {});

    open_from_menu(&mut harness);
    harness.get_by_role_and_label(Role::Button, "Save");
    assert!(harness.query_by_label("Commit name").is_none());
    harness.state_mut().settings = None;
    harness.run();

    // The identity has not been read yet: the fields come with the answer.
    harness.state_mut().own_identity = true;
    open_from_menu(&mut harness);
    wait_until(&mut harness, |app| {
        app.settings
            .as_ref()
            .is_some_and(|form| form.identity.is_some())
    });
    harness.get_by_role_and_label(Role::TextInput, "Commit name");
    harness.get_by_role_and_label(Role::TextInput, "Commit email");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn save_is_disabled_while_the_identity_is_half_filled() {
    let dir = temp_dir("ui-settings-half");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    harness.state_mut().own_identity = true;
    harness.state_mut().identity = Some(None);
    open_from_menu(&mut harness);
    let disabled = |harness: &Harness<'_, App>| {
        let save = harness.get_by_role_and_label(Role::Button, "Save");
        save.accesskit_node().is_disabled()
    };
    assert!(!disabled(&harness));

    type_into(&mut harness, "Commit name", "Ann");
    assert!(disabled(&harness));
    type_into(&mut harness, "Commit email", "ann@example.com");
    assert!(!disabled(&harness));
    let _ = std::fs::remove_dir_all(dir);
}

/// The desktop's backend cannot write an identity.
#[cfg(not(feature = "linked"))]
#[test]
fn an_identity_that_cannot_be_written_says_so_on_the_app_line() {
    let dir = temp_dir("ui-settings-unwritten");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    harness.state_mut().own_identity = true;
    harness.state_mut().identity = Some(None);
    open_from_menu(&mut harness);
    type_into(&mut harness, "Commit name", "Ann");
    type_into(&mut harness, "Commit email", "ann@example.com");

    // With the identity fields the dialog is taller than the window, and scrolls.
    let save = harness.get_by_role_and_label(Role::Button, "Save");
    save.scroll_to_me();
    harness.run_steps(4);
    harness.get_by_role_and_label(Role::Button, "Save").click();
    harness.run_steps(2);
    wait_until(&mut harness, |app| {
        app.error.is_some() && app.identity == Some(None)
    });

    let line = harness.state().error.clone().unwrap();
    assert!(
        line.starts_with("Could not save the name and email: "),
        "{line}"
    );
    let _ = std::fs::remove_dir_all(dir);
}
