use super::support_tests::*;
use super::*;

const UUID: &str = "11111111-1111-4111-8111-111111111111";

/// A parent, a second item with its uuid, a sub-item and a done item old enough to archive.
fn repeated() -> String {
    format!("Plan uuid:{UUID}\nCopy uuid:{UUID}\nBook sub:{UUID}\nx 2020-01-02 2020-01-01 Old\n")
}

fn assert_unchanged(dir: &Path) {
    let lines: Vec<_> = repeated().lines().map(str::to_owned).collect();
    assert_eq!(file_lines(dir), lines);
}

/// Writes `contents` over the shown file and reads it, as after another program's write.
fn rewrite(app: &mut App, dir: &Path, contents: &str) {
    let file = dir.join("todo.txt");
    std::fs::write(&file, contents).unwrap();
    app.reload(&[resolve(&file).unwrap()]);
}

#[test]
fn a_file_with_a_repeated_uuid_takes_no_change() {
    let dir = temp_dir("uuids blocked");
    let mut app = app_with(&dir, &repeated());
    let items = app.library().unwrap().items.clone();
    app.new_item = "Other".to_owned();

    app.add_item();
    app.apply(Change::Add("Other".parse().unwrap()));
    app.start_sub_items(0);
    app.apply(Change::AddSub {
        index: 0,
        parent: items[0].clone(),
        item: "Sub".parse().unwrap(),
        uuid: Uuid::new_v4(),
    });
    app.toggle(0);
    let path = app.active.clone().unwrap();
    app.archive(&path, Instant::now());
    app.open_editor(0);

    assert_eq!(app.library().unwrap().items, items);
    assert_eq!(app.new_item, "Other");
    assert!(app.sub_item_mode.is_none());
    assert!(app.editing.is_none());
    assert!(app.file().unwrap().pending.is_empty());
    assert_unchanged(&dir);
    assert!(!dir.join("done.txt").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_archive_already_waiting_is_not_queued() {
    let dir = temp_dir("uuids waiting archive");
    let mut app = app_with(&dir, &repeated());
    let path = app.active.clone().unwrap();
    app.files[0].archive_wait = NaiveDate::from_ymd_opt(2021, 1, 1);

    app.archive_state(&path, None);

    assert!(app.file().unwrap().pending.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_fix_keeps_the_first_uuid_and_the_file_takes_changes_again() {
    let dir = temp_dir("uuids fix");
    let mut app = app_with(&dir, &repeated());

    app.apply(Change::RemoveRepeatedUuids);

    assert_eq!(errors(&app), Vec::<&str>::new());
    let fixed = [
        format!("Plan uuid:{UUID}"),
        "Copy".to_owned(),
        format!("Book sub:{UUID}"),
        "x 2020-01-02 2020-01-01 Old".to_owned(),
    ];
    assert_eq!(file_lines(&dir), fixed);
    app.new_item = "Other".to_owned();
    app.add_item();
    assert_eq!(file_lines(&dir).len(), fixed.len() + 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_reload_blocks_and_unblocks_the_file() {
    let dir = temp_dir("uuids reload");
    let mut app = app_with(&dir, "Plan\n");

    rewrite(&mut app, &dir, &repeated());
    app.toggle(0);
    assert_unchanged(&dir);

    rewrite(&mut app, &dir, "Plan\n");
    app.toggle(0);
    assert!(file_lines(&dir)[0].starts_with("x "));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_fix_redone_on_a_fixed_file_changes_nothing() {
    let dir = temp_dir("uuids fixed already");
    let app = app_with(&dir, &format!("Plan uuid:{UUID}\nBook sub:{UUID}\n"));
    let mut library = app.library().unwrap().clone();

    assert!(Change::RemoveRepeatedUuids.redo(&mut library));

    assert_eq!(library.items, app.library().unwrap().items);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_move_into_a_file_with_a_repeated_uuid_is_refused() {
    let dir = temp_dir("uuids move target");
    let mut app = app_with(&dir, "Alpha\n");
    std::fs::write(dir.join("work.txt"), repeated()).unwrap();
    let work = OpenFile::loaded(load_library(&dir.join("work.txt")).unwrap(), None);
    let path = work.path.clone();
    app.files.push(work);

    assert!(open_editor(&mut app, 0).targets.is_empty());
    app.move_item(&path);

    assert_eq!(
        app.editing.as_ref().unwrap().error.as_deref(),
        Some("work.txt has items that share a uuid; fix them there first.")
    );
    assert_eq!(file_lines(&dir), ["Alpha"]);
    assert_eq!(
        std::fs::read_to_string(dir.join("work.txt")).unwrap(),
        repeated()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_open_dialog_is_refused_after_a_reload_brings_a_repeated_uuid() {
    let dir = temp_dir("uuids open dialog");
    let mut app = app_with(&dir, "Plan\n");
    std::fs::write(dir.join("work.txt"), "Report\n").unwrap();
    let work = OpenFile::loaded(load_library(&dir.join("work.txt")).unwrap(), None);
    let path = work.path.clone();
    app.files.push(work);
    open_editor(&mut app, 0).line = "Plan the trip".to_owned();
    rewrite(&mut app, &dir, &format!("Plan\n{}", repeated()));

    let refused = |app: &mut App| {
        let error = app.editing.as_mut().expect("the dialog stays").error.take();
        assert_eq!(
            error.as_deref(),
            Some("Items in this file share a uuid; close the dialog and fix them first.")
        );
    };
    app.save_edit();
    refused(&mut app);
    app.ask_delete();
    app.delete_item();
    refused(&mut app);
    app.move_item(&path);
    refused(&mut app);

    assert_eq!(file_lines(&dir)[0], "Plan");
    assert_eq!(file_lines(&dir).len(), 5);
    assert_eq!(
        std::fs::read_to_string(dir.join("work.txt")).unwrap(),
        "Report\n"
    );
    assert!(app.files.iter().all(|file| file.pending.is_empty()));
    let _ = std::fs::remove_dir_all(dir);
}
