use super::support_tests::*;
use super::*;

const A: &str = "11111111-1111-4111-8111-111111111111";
const B: &str = "22222222-2222-4222-8222-222222222222";

/// A cycle of two, a sub-item of one of them and a done item old enough to archive.
fn cycle() -> String {
    format!(
        "Paint uuid:{A} sub:{B}\nSand uuid:{B} sub:{A}\nBuy paper sub:{A}\n\
         x 2020-01-02 2020-01-01 Old\n"
    )
}

/// `cycle` without the two links that close it.
fn fixed() -> [String; 4] {
    [
        format!("Paint uuid:{A}"),
        format!("Sand uuid:{B}"),
        format!("Buy paper sub:{A}"),
        "x 2020-01-02 2020-01-01 Old".to_owned(),
    ]
}

fn assert_unchanged(dir: &Path) {
    let lines: Vec<_> = cycle().lines().map(str::to_owned).collect();
    assert_eq!(file_lines(dir), lines);
}

/// Writes `contents` over the shown file and reads it, as after another program's write.
fn rewrite(app: &mut App, dir: &Path, contents: &str) {
    let file = dir.join("todo.txt");
    std::fs::write(&file, contents).unwrap();
    app.reload(&[resolve(&file).unwrap()]);
}

#[test]
fn a_file_with_a_link_cycle_takes_no_change() {
    let dir = temp_dir("cycles blocked");
    let mut app = app_with(&dir, &cycle());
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
fn the_cycle_fix_keeps_the_uuids_and_the_file_takes_changes_again() {
    let dir = temp_dir("cycles fix");
    let mut app = app_with(&dir, &cycle());

    app.apply(Change::RemoveLinkCycles);

    assert_eq!(errors(&app), Vec::<&str>::new());
    assert_eq!(file_lines(&dir), fixed());
    app.new_item = "Other".to_owned();
    app.add_item();
    assert_eq!(file_lines(&dir).len(), fixed().len() + 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn repeated_uuids_are_fixed_before_a_link_cycle() {
    let dir = temp_dir("cycles and uuids");
    let uuid = "33333333-3333-4333-8333-333333333333";
    let both = format!("{}Clean uuid:{uuid}\nCopy uuid:{uuid}\n", cycle());
    let mut app = app_with(&dir, &both);
    let lines = |contents: &str| contents.lines().map(str::to_owned).collect::<Vec<_>>();

    app.apply(Change::RemoveLinkCycles);
    assert_eq!(file_lines(&dir), lines(&both));

    app.apply(Change::RemoveRepeatedUuids);
    app.new_item = "Other".to_owned();
    app.add_item();
    let uuids_fixed = both.replace(&format!("Copy uuid:{uuid}"), "Copy");
    assert_eq!(file_lines(&dir), lines(&uuids_fixed));

    app.apply(Change::RemoveLinkCycles);
    let mut expected = fixed().to_vec();
    expected.extend([format!("Clean uuid:{uuid}"), "Copy".to_owned()]);
    assert_eq!(file_lines(&dir), expected);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_move_into_a_file_with_a_link_cycle_is_refused() {
    let dir = temp_dir("cycles move target");
    let mut app = app_with(&dir, "Alpha\n");
    std::fs::write(dir.join("work.txt"), cycle()).unwrap();
    let work = OpenFile::loaded(load_library(&dir.join("work.txt")).unwrap(), None);
    let path = work.path.clone();
    app.files.push(work);

    assert!(open_editor(&mut app, 0).targets.is_empty());
    app.move_item(&path);

    assert_eq!(
        app.editing.as_ref().unwrap().error.as_deref(),
        Some("work.txt has a link cycle; fix it there first.")
    );
    assert_eq!(file_lines(&dir), ["Alpha"]);
    assert_eq!(
        std::fs::read_to_string(dir.join("work.txt")).unwrap(),
        cycle()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_open_dialog_is_refused_after_a_reload_brings_a_link_cycle() {
    let dir = temp_dir("cycles open dialog");
    let mut app = app_with(&dir, "Plan\n");
    open_editor(&mut app, 0).line = "Plan the trip".to_owned();
    rewrite(&mut app, &dir, &format!("Plan\n{}", cycle()));

    app.save_edit();

    assert_eq!(
        app.editing
            .as_ref()
            .expect("the dialog stays")
            .error
            .as_deref(),
        Some("Items in this file form a link cycle; close the dialog and fix it first.")
    );
    assert_eq!(file_lines(&dir)[0], "Plan");
    assert_eq!(file_lines(&dir).len(), 5);
    assert!(app.file().unwrap().pending.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}
