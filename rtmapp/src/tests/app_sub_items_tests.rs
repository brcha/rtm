use super::support_tests::*;
use super::*;
use rstest::rstest;

const UUID: &str = "11111111-1111-4111-8111-111111111111";

fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// Writes `contents` over the shown file and reads it, as after another program's write.
fn rewrite(app: &mut App, dir: &Path, contents: &str) {
    let file = dir.join("todo.txt");
    std::fs::write(&file, contents).unwrap();
    app.reload(&[resolve(&file).unwrap()]);
}

fn add(app: &mut App, text: &str) {
    app.new_item = text.to_owned();
    app.add_item();
}

fn library(lines: &[&str]) -> TodoLibrary {
    let mut library = TodoLibrary::new("todo.txt".to_owned());
    library.items = lines.iter().map(|line| line.parse().unwrap()).collect();
    library
}

fn add_sub(library: &TodoLibrary, parent: usize, text: &str, uuid: Uuid) -> Change {
    Change::AddSub {
        index: parent,
        parent: library.items[parent].clone(),
        item: text.parse().unwrap(),
        uuid,
    }
}

#[test]
fn the_mode_starts_on_an_open_item_only() {
    let dir = temp_dir("sub items start");
    let mut app = app_with(&dir, "Open\nx 2026-01-02 2026-01-01 Done\n");

    app.start_sub_items(1);
    assert!(app.sub_item_mode.is_none());
    app.start_sub_items(5);
    assert!(app.sub_item_mode.is_none());
    app.start_sub_items(0);
    assert_eq!(app.sub_item_parent(), Some(0));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn every_enter_adds_a_sub_item_and_the_parent_gets_its_uuid_once() {
    let dir = temp_dir("sub items two");
    let mut app = app_with(&dir, "Plan\nOther\n");
    app.start_sub_items(0);

    add(&mut app, "One");
    add(&mut app, "Two");

    let items = &app.library().unwrap().items;
    let uuid = items[0].uuid.expect("the parent has a uuid");
    assert_eq!(items.len(), 4);
    for (item, description) in items[2..].iter().zip(["One", "Two"]) {
        assert_eq!(item.description, description);
        assert_eq!(item.sub, Some(uuid));
        assert_eq!(item.creation_date, Some(today()));
    }
    assert_eq!(app.new_item, "");
    assert_eq!(app.sub_item_parent(), Some(0));
    assert_eq!(file_lines(&dir)[0], format!("Plan uuid:{uuid}"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_parent_with_a_uuid_keeps_it() {
    let dir = temp_dir("sub items keep");
    let mut app = app_with(&dir, &format!("Plan uuid:{UUID}\n"));
    app.start_sub_items(0);

    add(&mut app, "One");

    let items = &app.library().unwrap().items;
    assert_eq!(items[0].uuid, Some(Uuid::parse_str(UUID).unwrap()));
    assert_eq!(items[1].sub, items[0].uuid);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_mode_ends_when_the_parent_is_completed_deleted_or_another_tab_is_shown() {
    let dir = temp_dir("sub items end");
    let mut app = app_with(&dir, "Plan\nOther\n");

    app.start_sub_items(0);
    app.toggle(0);
    assert_eq!(app.sub_item_parent(), None);
    assert!(app.sub_item_mode.is_none());
    add(&mut app, "Top level");
    assert!(app.library().unwrap().items[2].sub.is_none());

    app.start_sub_items(1);
    let original = app.library().unwrap().items[1].clone();
    app.apply(Change::Delete {
        index: 1,
        removing: vec![original.clone()],
        original,
    });
    assert_eq!(app.sub_item_parent(), None);

    app.start_sub_items(1);
    let path = app.active.clone().unwrap();
    app.switch(&path);
    assert_eq!(app.sub_item_parent(), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_mode_ends_when_a_reload_brings_the_parent_changed() {
    let dir = temp_dir("sub items changed");
    let mut app = app_with(&dir, "Plan\nOther\n");
    app.start_sub_items(0);

    rewrite(&mut app, &dir, "Plan, edited elsewhere\nOther\n");

    assert_eq!(app.sub_item_parent(), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_reload_that_renumbers_keeps_the_mode_and_the_next_sub_item_links_under_the_parent() {
    let dir = temp_dir("sub items renumber");
    let mut app = app_with(&dir, "Plan\nOther\n");
    app.start_sub_items(0);
    add(&mut app, "One");

    let uuid = app.library().unwrap().items[0].uuid.unwrap();
    rewrite(
        &mut app,
        &dir,
        &format!("First\nPlan uuid:{uuid}\nOther\nOne sub:{uuid}\n"),
    );
    assert_eq!(app.sub_item_parent(), Some(1));
    add(&mut app, "Two");

    let items = &app.library().unwrap().items;
    assert_eq!(items[4].description, "Two");
    assert_eq!(items[4].sub, Some(uuid));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn saving_the_parents_edit_keeps_the_mode_on_the_edited_item() {
    let dir = temp_dir("sub items edit");
    let mut app = app_with(&dir, "Plan\nOther\n");
    app.start_sub_items(0);

    open_editor(&mut app, 0).line = "Plan, edited".into();
    app.save_edit();
    assert_eq!(app.sub_item_parent(), Some(0));
    add(&mut app, "One");

    let items = &app.library().unwrap().items;
    assert_eq!(items[0].description, "Plan, edited");
    assert_eq!(items[2].sub, items[0].uuid);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_typed_sub_tag_is_refused_and_nothing_is_added() {
    let dir = temp_dir("sub items typed");
    let mut app = app_with(&dir, "Plan\n");
    app.start_sub_items(0);
    let text = format!("One sub:{UUID}");

    add(&mut app, &text);

    assert_eq!(app.new_item, text);
    assert_eq!(app.library().unwrap().items.len(), 1);
    assert!(
        app.error
            .as_deref()
            .unwrap()
            .starts_with("Could not add the item")
    );
    assert!(app.file().unwrap().pending.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_change_redone_on_two_equal_lists_writes_the_same_uuid() {
    let library = library(&["Plan"]);
    let change = add_sub(&library, 0, "One", Uuid::new_v4());
    let (mut first, mut again) = (library.clone(), library);

    assert!(change.redo(&mut first));
    assert!(change.redo(&mut again));

    assert_eq!(first, again);
    assert_eq!(first.items[1].sub, first.items[0].uuid);
}

#[test]
fn two_changes_redone_in_order_on_a_list_read_again_link_under_one_uuid() {
    let mut made = library(&["Plan"]);
    let uuid = Uuid::new_v4();
    let first = add_sub(&made, 0, "One", uuid);
    assert!(first.redo(&mut made));
    // The second holds the parent as the first left it.
    let second = add_sub(&made, 0, "Two", uuid);

    let mut again = library(&["Plan"]);
    assert!(first.redo(&mut again));
    assert!(second.redo(&mut again));

    assert_eq!(again.items[0].uuid, Some(uuid));
    assert_eq!(again.items[1].sub, Some(uuid));
    assert_eq!(again.items[2].sub, Some(uuid));
    assert_eq!(again.items.len(), 3);
}

#[rstest]
#[case::edited("Plan, edited")]
#[case::completed("x 2026-01-02 2026-01-01 Plan")]
fn a_change_whose_parent_changed_or_was_completed_is_not_redone(#[case] line: &str) {
    let original = library(&["Plan"]);
    let change = add_sub(&original, 0, "One", Uuid::new_v4());

    let mut changed = library(&[line]);
    let before = changed.clone();
    assert!(!change.redo(&mut changed));
    assert_eq!(changed, before);
}

#[test]
fn a_commit_message_names_the_line_of_the_sub_item() {
    let library = library(&["Plan"]);
    let change = add_sub(&library, 0, "One due:2026-12-24", Uuid::new_v4());
    assert_eq!(
        change.describe().unwrap().to_string(),
        "rtm: add One due:2026-12-24"
    );
}
