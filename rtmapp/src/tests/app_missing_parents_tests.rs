use super::support_tests::*;
use super::*;

const A: &str = "11111111-1111-4111-8111-111111111111";
const B: &str = "22222222-2222-4222-8222-222222222222";
const GONE: &str = "99999999-9999-4999-8999-999999999999";

/// A parent with a sub-item, an item whose parent is not in the file with an item below it, and a
/// done item old enough to archive.
fn missing() -> String {
    format!(
        "Plan uuid:{A}\nBook sub:{A}\nLost uuid:{B} sub:{GONE}\nBelow sub:{B}\n\
         x 2020-01-02 2020-01-01 Old\n"
    )
}

/// `missing` without the `sub:` that names no item.
fn fixed() -> [String; 5] {
    [
        format!("Plan uuid:{A}"),
        format!("Book sub:{A}"),
        format!("Lost uuid:{B}"),
        format!("Below sub:{B}"),
        "x 2020-01-02 2020-01-01 Old".to_owned(),
    ]
}

fn assert_unchanged(dir: &Path) {
    let lines: Vec<_> = missing().lines().map(str::to_owned).collect();
    assert_eq!(file_lines(dir), lines);
}

/// Writes `contents` over the shown file and reads it, as after another program's write.
fn rewrite(app: &mut App, dir: &Path, contents: &str) {
    let file = dir.join("todo.txt");
    std::fs::write(&file, contents).unwrap();
    app.reload(&[resolve(&file).unwrap()]);
}

#[test]
fn a_file_with_a_missing_parent_takes_no_change() {
    let dir = temp_dir("missing blocked");
    let mut app = app_with(&dir, &missing());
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
    let file = app.file().unwrap();
    assert!(file.completion.is_none() && file.pending.is_empty());
    assert_unchanged(&dir);
    assert!(!dir.join("done.txt").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_fix_keeps_the_uuid_and_the_file_takes_changes_again() {
    let dir = temp_dir("missing fix");
    let mut app = app_with(&dir, &missing());

    app.apply(Change::RemoveMissingParents);

    assert_eq!(errors(&app), Vec::<&str>::new());
    assert_eq!(file_lines(&dir), fixed());
    app.new_item = "Other".to_owned();
    app.add_item();
    assert_eq!(file_lines(&dir).len(), fixed().len() + 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_missing_parent_is_fixed_after_repeated_uuids_and_a_link_cycle() {
    let dir = temp_dir("missing third");
    let [c, d, e] = [
        "33333333-3333-4333-8333-333333333333",
        "44444444-4444-4444-8444-444444444444",
        "55555555-5555-4555-8555-555555555555",
    ];
    let all = format!(
        "Paint uuid:{c} sub:{d}\nSand uuid:{d} sub:{c}\nClean uuid:{e}\nCopy uuid:{e}\n\
         Lost sub:{GONE}\n"
    );
    let lines = |contents: &str| contents.lines().map(str::to_owned).collect::<Vec<_>>();
    let mut app = app_with(&dir, &all);

    app.apply(Change::RemoveMissingParents);
    assert_eq!(file_lines(&dir), lines(&all));
    app.apply(Change::RemoveLinkCycles);
    assert_eq!(file_lines(&dir), lines(&all));

    app.apply(Change::RemoveRepeatedUuids);
    let uuids_fixed = all.replace(&format!("Copy uuid:{e}"), "Copy");
    assert_eq!(file_lines(&dir), lines(&uuids_fixed));
    app.apply(Change::RemoveMissingParents);
    assert_eq!(file_lines(&dir), lines(&uuids_fixed));

    app.apply(Change::RemoveLinkCycles);
    let cycles_fixed = uuids_fixed
        .replace(&format!(" sub:{d}"), "")
        .replace(&format!(" sub:{c}"), "");
    assert_eq!(file_lines(&dir), lines(&cycles_fixed));
    app.new_item = "Other".to_owned();
    app.add_item();
    assert_eq!(file_lines(&dir).len(), 5);

    app.apply(Change::RemoveMissingParents);
    assert_eq!(file_lines(&dir).last().map(String::as_str), Some("Lost"));
    app.add_item();
    assert_eq!(file_lines(&dir).len(), 6);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_reload_blocks_and_unblocks_the_file() {
    let dir = temp_dir("missing reload");
    let mut app = app_with(&dir, &format!("Plan uuid:{A}\nBook sub:{A}\n"));

    rewrite(&mut app, &dir, &format!("Book sub:{A}\n"));
    assert!(matches!(
        app.file().unwrap().broken_links(),
        Some(BrokenLinks::MissingParents(_))
    ));
    app.new_item = "Other".to_owned();
    app.add_item();
    assert_eq!(file_lines(&dir), [format!("Book sub:{A}")]);

    rewrite(&mut app, &dir, &format!("Plan uuid:{A}\nBook sub:{A}\n"));
    assert!(app.file().unwrap().broken_links().is_none());
    app.add_item();
    assert_eq!(file_lines(&dir).len(), 3);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_move_into_a_file_with_a_missing_parent_is_refused() {
    let dir = temp_dir("missing move target");
    let mut app = app_with(&dir, "Alpha\n");
    std::fs::write(dir.join("work.txt"), missing()).unwrap();
    let work = OpenFile::loaded(load_library(&dir.join("work.txt")).unwrap(), None);
    let path = work.path.clone();
    app.files.push(work);

    assert!(open_editor(&mut app, 0).targets.is_empty());
    app.move_item(&path);

    assert_eq!(
        app.editing.as_ref().unwrap().error.as_deref(),
        Some("work.txt has an item whose parent is not in it; fix it there first.")
    );
    assert_eq!(file_lines(&dir), ["Alpha"]);
    assert_eq!(
        std::fs::read_to_string(dir.join("work.txt")).unwrap(),
        missing()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_open_dialog_is_refused_after_a_reload_brings_a_missing_parent() {
    let dir = temp_dir("missing open dialog");
    let mut app = app_with(&dir, "Plan\n");
    open_editor(&mut app, 0).line = "Plan the trip".to_owned();
    rewrite(&mut app, &dir, &format!("Plan\n{}", missing()));

    app.save_edit();

    assert_eq!(
        app.editing
            .as_ref()
            .expect("the dialog stays")
            .error
            .as_deref(),
        Some(
            "An item in this file names a parent that is not in it; close the dialog and fix it \
             first."
        )
    );
    assert_eq!(file_lines(&dir)[0], "Plan");
    assert_eq!(file_lines(&dir).len(), 6);
    assert!(app.file().unwrap().pending.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}
