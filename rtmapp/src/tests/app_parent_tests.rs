use super::support_tests::*;
use super::*;

const PLAN: Uuid = Uuid::from_u128(1);
const STEP: Uuid = Uuid::from_u128(2);

fn library(lines: &[&str]) -> TodoLibrary {
    let mut library = TodoLibrary::new("todo.txt".to_owned());
    library.items = lines.iter().map(|line| line.parse().unwrap()).collect();
    library
}

fn lines(library: &TodoLibrary) -> Vec<String> {
    library.items.iter().map(ToString::to_string).collect()
}

/// The change that moves the item at `index` under `parent`, or to the top level, with the uuid
/// the parent receives.
fn set_parent(library: &TodoLibrary, index: usize, parent: Option<(usize, Uuid)>) -> Change {
    Change::SetParent {
        index,
        item: library.items[index].clone(),
        parent: parent.map(|(at, uuid)| (at, library.items[at].clone(), uuid)),
    }
}

fn tree() -> String {
    format!(
        "Plan uuid:{PLAN}\nStep uuid:{STEP} sub:{PLAN}\nSub step sub:{STEP}\nOther\n\
         x 2026-01-02 2026-01-01 Done sub:{PLAN}\n"
    )
}

#[test]
fn make_top_level_takes_the_sub_off_and_the_items_below_go_with_the_item() {
    let dir = temp_dir("parent top level");
    let mut app = app_with(&dir, &tree());

    app.make_top_level(1);

    let expected = tree().replace(&format!(" sub:{PLAN}\nSub"), "\nSub");
    assert_eq!(file_lines(&dir).join("\n") + "\n", expected);
    let items = &app.library().unwrap().items;
    assert_eq!(items[0].uuid, Some(PLAN));
    assert_eq!(items[1].sub, None);
    assert_eq!(items[2].sub, Some(STEP));
    assert_eq!(app.file().unwrap().pending.len(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn make_top_level_changes_nothing_on_a_top_level_item_a_done_item_or_a_missing_one() {
    let dir = temp_dir("parent top level nothing");
    let mut app = app_with(&dir, &tree());

    for index in [0, 3, 4, 99] {
        app.make_top_level(index);
    }

    assert_eq!(file_lines(&dir).join("\n") + "\n", tree());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn make_top_level_is_not_applied_to_a_file_with_a_repeated_uuid() {
    let dir = temp_dir("parent top level broken");
    let contents = format!("Plan uuid:{PLAN}\nCopy uuid:{PLAN}\nStep sub:{PLAN}\n");
    let mut app = app_with(&dir, &contents);

    app.make_top_level(2);

    assert_eq!(file_lines(&dir).join("\n") + "\n", contents);
    assert_eq!(app.library().unwrap().items[2].sub, Some(PLAN));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn make_top_level_on_the_sub_item_modes_parent_keeps_the_mode() {
    let dir = temp_dir("parent top level mode");
    let mut app = app_with(&dir, &tree());
    app.start_sub_items(1);

    app.make_top_level(1);
    assert_eq!(app.sub_item_parent(), Some(1));
    app.new_item = "Child".to_owned();
    app.add_item();

    let items = &app.library().unwrap().items;
    assert_eq!(items[1].sub, None);
    assert_eq!(items.last().unwrap().description, "Child");
    assert_eq!(items.last().unwrap().sub, Some(STEP));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_change_redone_on_two_equal_lists_writes_the_same_uuid() {
    let library = library(&["Plan", "One", "Two"]);
    let change = set_parent(&library, 1, Some((0, Uuid::new_v4())));
    let (mut first, mut again) = (library.clone(), library);

    assert!(change.redo(&mut first));
    assert!(change.redo(&mut again));

    assert_eq!(first, again);
    assert_eq!(first.items[1].sub, first.items[0].uuid);
    assert!(first.items[0].uuid.is_some());
}

#[test]
fn two_moves_under_one_parent_without_a_uuid_redone_in_order_link_under_one_uuid() {
    let mut made = library(&["Plan", "One", "Two"]);
    let uuid = Uuid::new_v4();
    let first = set_parent(&made, 1, Some((0, uuid)));
    assert!(first.redo(&mut made));
    // The second holds the parent as the first left it.
    let second = set_parent(&made, 2, Some((0, uuid)));

    let mut again = library(&["Plan", "One", "Two"]);
    assert!(first.redo(&mut again));
    assert!(second.redo(&mut again));

    assert_eq!(again.items[0].uuid, Some(uuid));
    assert_eq!(again.items[1].sub, Some(uuid));
    assert_eq!(again.items[2].sub, Some(uuid));
}

#[test]
fn a_move_is_not_redone_when_the_item_or_the_parent_changed_or_the_two_cannot_be_told_apart() {
    let original = library(&["Plan", "One"]);
    let change = set_parent(&original, 1, Some((0, Uuid::new_v4())));

    for lines in [
        ["Plan", "One, edited"],
        ["Plan, edited", "One"],
        ["x 2026-01-02 2026-01-01 Plan", "One"],
        ["Plan", "x 2026-01-02 2026-01-01 One"],
    ] {
        let mut changed = library(&lines);
        let before = changed.clone();
        assert!(!change.redo(&mut changed), "{lines:?}");
        assert_eq!(changed, before);
    }

    // A list read again that has the parent below the item: the move is refused as the item's own
    // tree.
    let before = library(&[
        "Plan sub:00000000-0000-0000-0000-00000000000a",
        "Mid uuid:00000000-0000-0000-0000-00000000000a",
        "One uuid:00000000-0000-0000-0000-00000000000b",
    ]);
    let change = set_parent(&before, 2, Some((0, Uuid::new_v4())));
    let mut below = library(&[
        "Plan sub:00000000-0000-0000-0000-00000000000a",
        "Mid uuid:00000000-0000-0000-0000-00000000000a sub:00000000-0000-0000-0000-00000000000b",
        "One uuid:00000000-0000-0000-0000-00000000000b",
    ]);
    let unchanged = below.clone();
    assert!(!change.redo(&mut below));
    assert_eq!(below, unchanged);

    // A list read again that holds one line for both: the item would go under itself.
    let same = library(&["Same", "Same"]);
    let change = set_parent(&same, 1, Some((0, Uuid::new_v4())));
    let mut one = library(&["Same"]);
    assert!(!change.redo(&mut one));
    assert_eq!(lines(&one), ["Same"]);
}

#[test]
fn a_move_is_described_by_the_item_for_a_parent_and_for_the_top_level() {
    let library = library(&["Plan", "One due:2026-12-24"]);
    let under = set_parent(&library, 1, Some((0, Uuid::new_v4())));
    let top = set_parent(&library, 1, None);
    assert_eq!(under.describe(), "rtm: move One");
    assert_eq!(top.describe(), "rtm: move One");
}
