use super::*;
use rstest::rstest;

#[test]
fn form_round_trips_the_sync_settings() {
    let config = AppConfig {
        sync: false,
        sync_interval_minutes: 25,
        ..AppConfig::default()
    };
    let form = SettingsForm::new(&config);
    assert!(!form.sync);
    assert_eq!(form.interval, 25);
    let mut written = AppConfig::default();
    form.apply(&mut written);
    assert!(!written.sync);
    assert_eq!(written.sync_interval_minutes, 25);
}

#[test]
fn apply_leaves_other_keys_alone() {
    let mut config = AppConfig {
        file_name: Some("/tmp/todo.txt".to_owned()),
        show_completed_items: true,
        reverse_sort: true,
        ..AppConfig::default()
    };
    let before = config.clone();
    let form = SettingsForm {
        theme: egui::ThemePreference::System,
        sync: false,
        interval: 0,
        auto_archive: false,
        archive_days: 30,
        check_for_updates: true,
        beta: false,
        identity: None,
    };
    form.apply(&mut config);
    assert_eq!(
        config,
        AppConfig {
            sync: false,
            sync_interval_minutes: 0,
            ..before
        }
    );
}

#[test]
fn form_round_trips_the_archive_settings() {
    let config = AppConfig {
        auto_archive: true,
        archive_older_than_days: 7,
        ..AppConfig::default()
    };
    let form = SettingsForm::new(&config);
    assert!(form.auto_archive);
    assert_eq!(form.archive_days, 7);
    let mut written = AppConfig::default();
    form.apply(&mut written);
    assert!(written.auto_archive);
    assert_eq!(written.archive_older_than_days, 7);
}

#[test]
fn form_round_trips_the_update_settings() {
    let config = AppConfig {
        check_for_updates: false,
        update_channel: "beta".to_owned(),
        ..AppConfig::default()
    };
    let form = SettingsForm::new(&config);
    assert!(!form.check_for_updates);
    assert!(form.beta);
    let mut written = AppConfig::default();
    form.apply(&mut written);
    assert!(!written.check_for_updates);
    assert_eq!(written.update_channel, "beta");
}

#[test]
fn an_unknown_channel_is_saved_as_stable() {
    let config = AppConfig {
        update_channel: "nightly".to_owned(),
        ..AppConfig::default()
    };
    let mut written = config.clone();
    SettingsForm::new(&config).apply(&mut written);
    assert_eq!(written.update_channel, "stable");
}

#[rstest]
#[case::dark("dark", egui::ThemePreference::Dark)]
#[case::light("light", egui::ThemePreference::Light)]
fn form_round_trips_the_theme(#[case] name: &str, #[case] theme: egui::ThemePreference) {
    let config = AppConfig {
        theme: name.to_owned(),
        ..AppConfig::default()
    };
    let form = SettingsForm::new(&config);
    assert_eq!(form.theme, theme);
    let mut written = AppConfig::default();
    form.apply(&mut written);
    assert_eq!(written.theme, name);
}

#[test]
fn an_unknown_theme_is_saved_as_system() {
    let config = AppConfig {
        theme: "solarized".to_owned(),
        ..AppConfig::default()
    };
    let mut written = config.clone();
    SettingsForm::new(&config).apply(&mut written);
    assert_eq!(written.theme, "system");
}

#[rstest]
#[case::both(" Ann ", "ann@example.com", true, Some("Ann"))]
#[case::neither("", "  ", true, None)]
#[case::no_email("Ann", "", false, None)]
#[case::no_name("", "ann@example.com", false, None)]
fn the_identity_is_saved_only_whole(
    #[case] name: &str,
    #[case] email: &str,
    #[case] savable: bool,
    #[case] saved: Option<&str>,
) {
    let mut form = SettingsForm::new(&AppConfig::default());
    form.identity = Some(Identity {
        name: name.to_owned(),
        email: email.to_owned(),
    });
    assert_eq!(form.savable(), savable);
    let identity = form.new_identity();
    assert_eq!(identity.as_ref().map(|i| i.name.as_str()), saved);
}
