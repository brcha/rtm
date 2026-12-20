use super::support_tests::*;
use super::*;

fn days_ago(days: u64) -> String {
    let date = Local::now().date_naive() - Days::new(days);
    date.format("%Y-%m-%d").to_string()
}

fn done_lines(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("done.txt"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn todo_path(app: &App) -> PathBuf {
    app.active.clone().unwrap()
}

#[test]
fn the_commit_message_names_one_item_or_counts_them() {
    let item = |line: &str| line.parse::<TodoItem>().unwrap();
    let cutoff = Local::now().date_naive();
    let one = Change::Archive {
        cutoff,
        archived: vec![item("x 2026-01-02 Pay rent +Home")],
    };
    assert_eq!(one.describe().unwrap().to_string(), "rtm: archive Pay rent");
    let two = Change::Archive {
        cutoff,
        archived: vec![item("x Pay rent"), item("x Call mom")],
    };
    assert_eq!(two.describe().unwrap().to_string(), "rtm: archive 2 items");
}

#[test]
fn archiving_moves_only_items_completed_before_the_age() {
    let dir = temp_dir("archive age");
    let (old, recent) = (days_ago(30), days_ago(1));
    let mut app = app_with(
        &dir,
        &format!("Open\nx {old} Old\nx {recent} Recent\nx Undated\n"),
    );
    app.config.archive_older_than_days = 7;

    app.archive(&todo_path(&app), Instant::now());

    assert_eq!(file_lines(&dir), ["Open", &format!("x {recent} Recent")]);
    assert_eq!(
        done_lines(&dir),
        [format!("x {old} Old"), "x Undated".into()]
    );
    let library = app.library().unwrap();
    assert_eq!(library.items.len(), 2);
    assert!(app.file().unwrap().pending.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn nothing_to_archive_writes_nothing() {
    let dir = temp_dir("archive nothing");
    let contents = format!("Open\nx {} Done today\n", days_ago(0));
    let mut app = app_with(&dir, &contents);
    app.config.archive_older_than_days = 0;

    app.archive(&todo_path(&app), Instant::now());

    assert_eq!(
        std::fs::read_to_string(dir.join("todo.txt")).unwrap(),
        contents
    );
    assert!(!dir.join("done.txt").exists());
    assert!(app.file().unwrap().archived_at.is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn automatic_archiving_runs_on_open_and_then_once_a_day() {
    let dir = temp_dir("archive daily");
    let old = days_ago(60);
    let mut app = app_with(&dir, &format!("Open\nx {old} First\n"));
    app.config.auto_archive = true;
    let start = Instant::now();

    app.archive_due(start);
    assert_eq!(file_lines(&dir), ["Open"]);
    assert_eq!(done_lines(&dir), [format!("x {old} First")]);

    // Another program completes an item; the app reads it as it would.
    std::fs::write(dir.join("todo.txt"), format!("Open\nx {old} Second\n")).unwrap();
    app.files[0].reload(None);
    app.archive_due(start + Duration::from_secs(60 * 60));
    assert_eq!(file_lines(&dir), ["Open", &format!("x {old} Second")]);

    app.archive_due(start + ARCHIVE_INTERVAL);
    assert_eq!(file_lines(&dir), ["Open"]);
    assert_eq!(
        done_lines(&dir),
        [format!("x {old} First"), format!("x {old} Second")]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_done_sub_item_of_an_open_parent_starts_no_archive() {
    let dir = temp_dir("archive held sub-item");
    let contents = format!(
        "House uuid:00000000-0000-0000-0000-000000000001\n\
         x {} Oven sub:00000000-0000-0000-0000-000000000001\n",
        days_ago(60)
    );
    let mut app = app_with(&dir, &contents);

    app.archive(&todo_path(&app), Instant::now());

    assert_eq!(
        std::fs::read_to_string(dir.join("todo.txt")).unwrap(),
        contents
    );
    assert!(!dir.join("done.txt").exists());
    assert!(app.file().unwrap().pending.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn automatic_archiving_moves_a_done_tree_whole() {
    let dir = temp_dir("archive tree");
    let (old, recent) = (days_ago(60), days_ago(1));
    let house = format!("x {old} House uuid:00000000-0000-0000-0000-000000000001");
    let oven = format!("x {old} Oven sub:00000000-0000-0000-0000-000000000001");
    let garden = format!("x {old} Garden uuid:00000000-0000-0000-0000-000000000002");
    let lawn = format!("x {recent} Lawn sub:00000000-0000-0000-0000-000000000002");
    let mut app = app_with(&dir, &format!("{house}\n{garden}\n{oven}\n{lawn}\n"));
    app.config.auto_archive = true;

    app.archive_due(Instant::now());

    assert_eq!(file_lines(&dir), [garden, lawn]);
    assert_eq!(done_lines(&dir), [house, oven]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn automatic_archiving_is_off_by_default() {
    let dir = temp_dir("archive off");
    let contents = format!("x {} Old\n", days_ago(60));
    let mut app = app_with(&dir, &contents);

    app.archive_due(Instant::now());

    assert_eq!(
        std::fs::read_to_string(dir.join("todo.txt")).unwrap(),
        contents
    );
    assert!(app.file().unwrap().archived_at.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_that_cannot_archive_does_not_shorten_the_repaint_wait() {
    let dir = temp_dir("archive repaint");
    let old = days_ago(60);
    let mut app = app_with(&dir, &format!("Open\nx {old} Old\n"));
    app.config.auto_archive = true;
    let delays = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let recorded = delays.clone();
    app.ctx
        .set_request_repaint_callback(move |info| recorded.lock().unwrap().push(info.delay));
    let start = Instant::now();
    app.files[0].archived_at = Some(start);
    let later = start + ARCHIVE_INTERVAL + Duration::from_secs(1);

    let library = app.files[0].library.take();
    app.archive_due(later);
    assert_eq!(*delays.lock().unwrap(), []);
    app.files[0].library = library;

    app.files[0].archive_asking = true;
    app.archive_due(later);
    assert_eq!(*delays.lock().unwrap(), []);

    app.files[0].archive_asking = false;
    app.archive_due(later);
    assert_eq!(done_lines(&dir), [format!("x {old} Old")]);
    assert_eq!(*delays.lock().unwrap(), [ARCHIVE_INTERVAL]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn only_a_new_archive_rule_in_settings_archives_again() {
    let dir = temp_dir("archive settings");
    let mut app = app_with(&dir, "Open\n");
    app.files[0].archived_at = Some(Instant::now());

    let mut form = SettingsForm::new(&app.config);
    form.interval = 25;
    app.settings = Some(form);
    app.save_settings();
    assert!(app.files[0].archived_at.is_some());

    let mut form = SettingsForm::new(&app.config);
    form.archive_days = 7;
    app.settings = Some(form);
    app.save_settings();
    assert!(app.files[0].archived_at.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_done_txt_open_in_another_tab_shows_the_archived_items() {
    let dir = temp_dir("archive done tab");
    std::fs::write(dir.join("done.txt"), "x 2025-12-01 Older\n").unwrap();
    let mut app = app_with(&dir, "Open\nx 2026-01-02 Pay rent\n");
    let done = load_library(&dir.join("done.txt")).unwrap();
    app.files.push(OpenFile::loaded(done, None));

    app.archive(&todo_path(&app), Instant::now());
    app.reload_changed();

    let lines: Vec<_> = app.files[1]
        .library
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|item| item.description.clone())
        .collect();
    assert_eq!(lines, ["Older", "Pay rent"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_override_archives_that_file_only() {
    let dir = temp_dir("archive override");
    let old = days_ago(60);
    std::fs::write(dir.join("work.txt"), format!("x {old} Work done\n")).unwrap();
    let mut app = app_with(&dir, &format!("x {old} Home done\n"));
    let work = load_library(&dir.join("work.txt")).unwrap();
    let work_path = PathBuf::from(&work.file_name);
    app.files.push(OpenFile::loaded(work, None));
    for file in &app.files {
        app.config.add_file(&file.path.to_string_lossy());
    }
    app.config
        .set_archive(&work_path.to_string_lossy(), Some((true, 30)));

    app.archive_due(Instant::now());

    assert!(!dir.join("done.txt").exists());
    assert_eq!(
        std::fs::read_to_string(dir.join("work.done.txt")).unwrap(),
        format!("x {old} Work done\n")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn saving_a_file_s_archive_settings_archives_it_again_only_when_they_changed() {
    let dir = temp_dir("archive dialog save");
    let mut app = app_with(&dir, "Open\n");
    let path = todo_path(&app);
    app.config.add_file(&path.to_string_lossy());
    app.files[0].archived_at = Some(Instant::now());

    app.open_archive_settings(&path);
    app.save_archive_settings();
    assert!(app.files[0].archived_at.is_some());

    app.open_archive_settings(&path);
    let form = app.archive_settings.as_mut().unwrap();
    assert_eq!(form.archive, path.with_file_name("done.txt"));
    form.use_app_wide = false;
    form.days = 3;
    app.save_archive_settings();
    assert!(app.files[0].archived_at.is_none());
    assert_eq!(app.config.archive_rule(&path), (false, 3));
    let saved = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert_eq!(saved.archive_rule(&path), (false, 3));
    let _ = std::fs::remove_dir_all(dir);
}

/// An app on `Old (done) / Alpha / Beta / Gamma` with automatic archiving on, the edit dialog open
/// on Beta, and the day's archive run since.
fn archived_while_editing_beta(name: &str) -> (PathBuf, App, String) {
    let dir = temp_dir(name);
    let old = format!("x {} Old", days_ago(60));
    let mut app = app_with(&dir, &format!("{old}\nAlpha\nBeta\nGamma\n"));
    app.config.auto_archive = true;
    open_editor(&mut app, 2).line = "Beta edited".to_owned();
    app.archive_due(Instant::now());
    assert_eq!(file_lines(&dir), [old.as_str(), "Alpha", "Beta", "Gamma"]);
    (dir, app, old)
}

#[test]
fn saving_an_edit_after_the_automatic_archive_edits_the_dialog_s_item() {
    let (dir, mut app, old) = archived_while_editing_beta("archive edit save");

    app.save_edit();

    assert_eq!(file_lines(&dir), ["Alpha", "Beta edited", "Gamma"]);
    assert_eq!(done_lines(&dir), [old]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn deleting_after_the_automatic_archive_deletes_the_dialog_s_item() {
    let (dir, mut app, old) = archived_while_editing_beta("archive edit delete");

    app.ask_delete();
    app.delete_item();

    assert_eq!(file_lines(&dir), ["Alpha", "Gamma"]);
    assert_eq!(done_lines(&dir), [old]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn cancelling_the_edit_writes_the_archive_held_meanwhile() {
    let (dir, mut app, old) = archived_while_editing_beta("archive edit cancel");

    app.cancel_edit();

    assert_eq!(file_lines(&dir), ["Alpha", "Beta", "Gamma"]);
    assert_eq!(done_lines(&dir), [old]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_archive_whose_save_failed_is_saved_later_and_archived_once() {
    let dir = temp_dir("archive failed save");
    let old = days_ago(30);
    let mut app = app_with(&dir, &format!("Open\nx {old} Old\n"));
    app.config.archive_older_than_days = 7;
    let todo = dir.join("todo.txt");
    let original = read_only(&todo);

    app.archive(&todo_path(&app), Instant::now());

    assert_eq!(done_lines(&dir), [format!("x {old} Old")]);
    assert_eq!(file_lines(&dir), ["Open", &format!("x {old} Old")]);
    let pending = &app.file().unwrap().pending;
    assert!(
        matches!(pending.as_slice(), [Change::Archive { archived, .. }] if archived.len() == 1),
        "{} pending",
        pending.len()
    );
    // A reload meanwhile (a pull, another program) keeps the archived item out of the list.
    app.file_mut().unwrap().reload(None);
    assert_eq!(app.library().unwrap().items.len(), 1);
    assert_eq!(app.file().unwrap().pending.len(), 1);

    std::fs::set_permissions(&todo, original).unwrap();
    let path = todo_path(&app);
    app.close(&path);

    assert!(app.files.is_empty());
    assert_eq!(file_lines(&dir), ["Open"]);
    assert_eq!(done_lines(&dir), [format!("x {old} Old")]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_archive_waits_for_the_answer_about_sub_items() {
    let house = "House uuid:00000000-0000-0000-0000-000000000001";
    let kitchen = "Kitchen uuid:00000000-0000-0000-0000-000000000002 \
                   sub:00000000-0000-0000-0000-000000000001";
    let oven = "Oven sub:00000000-0000-0000-0000-000000000002";
    let kitchen = format!("x {} {kitchen}", days_ago(60));
    let paid = format!("x {} Paid", days_ago(60));
    for yes in [true, false] {
        let dir = temp_dir(&format!("archive held by question {yes}"));
        let mut app = app_with(&dir, &format!("{house}\n{kitchen}\n{oven}\n{paid}\n"));
        app.config.auto_archive = true;

        app.toggle(0);
        app.archive_due(Instant::now());
        assert_eq!(file_lines(&dir), [house, &kitchen, oven, &paid]);

        app.answer_completion(yes);

        assert_eq!(errors(&app), Vec::<&str>::new());
        assert_eq!(done_lines(&dir), [paid.as_str()]);
        let lines = file_lines(&dir);
        if yes {
            let today = Local::now().date_naive();
            assert_eq!(
                lines,
                [
                    format!("x {today} {house}"),
                    kitchen.clone(),
                    format!("x {today} {oven}")
                ]
            );
        } else {
            assert_eq!(lines, [house, &kitchen, oven]);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
