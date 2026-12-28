use super::support_tests::*;
use super::*;
use rstest::rstest;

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

#[rstest]
fn make_top_level_changes_nothing_on_a_top_level_item_a_done_item_or_a_missing_one(
    #[values(0, 3, 4, 99)] index: usize,
) {
    let dir = temp_dir("parent top level nothing");
    let mut app = app_with(&dir, &tree());

    app.make_top_level(index);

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

#[rstest]
#[case::item_edited(["Plan", "One, edited"])]
#[case::parent_edited(["Plan, edited", "One"])]
#[case::parent_completed(["x 2026-01-02 2026-01-01 Plan", "One"])]
#[case::item_completed(["Plan", "x 2026-01-02 2026-01-01 One"])]
fn a_move_is_not_redone_when_the_item_or_the_parent_changed(#[case] lines: [&str; 2]) {
    let original = library(&["Plan", "One"]);
    let change = set_parent(&original, 1, Some((0, Uuid::new_v4())));
    let mut changed = library(&lines);
    let before = changed.clone();

    assert!(!change.redo(&mut changed));
    assert_eq!(changed, before);
}

#[test]
fn a_move_is_not_redone_when_it_would_put_the_item_under_itself() {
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
fn a_move_is_described_by_the_item_line_for_a_parent_and_for_the_top_level() {
    let library = library(&["Plan", "One due:2026-12-24"]);
    let under = set_parent(&library, 1, Some((0, Uuid::new_v4())));
    let top = set_parent(&library, 1, None);
    assert_eq!(
        under.describe().unwrap().to_string(),
        "rtm: move One due:2026-12-24"
    );
    assert_eq!(
        top.describe().unwrap().to_string(),
        "rtm: move One due:2026-12-24"
    );
}

/// Writes `contents` over the shown file and reads it, as after another program's write.
fn rewrite(app: &mut App, dir: &Path, contents: &str) {
    let file = dir.join("todo.txt");
    std::fs::write(&file, contents).unwrap();
    app.reload(&[resolve(&file).unwrap()]);
}

fn on_disk(dir: &Path) -> String {
    file_lines(dir).join("\n") + "\n"
}

#[rstest]
#[case::done(4)]
#[case::missing(99)]
fn neither_a_pick_nor_a_drag_starts_on_a_done_or_missing_item(
    #[case] index: usize,
    #[values(false, true)] drag: bool,
) {
    let dir = temp_dir("parent start refused");
    let mut app = app_with(&dir, &tree());

    app.start_move(index, drag);

    assert!(app.move_mode.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_pick_mode_ends_the_sub_item_mode_and_refuses_a_repeated_uuid() {
    let dir = temp_dir("parent start");
    let mut app = app_with(&dir, &tree());
    app.start_sub_items(0);
    app.start_move(1, false);
    assert_eq!(app.moved_item(), Some(1));
    assert!(app.sub_item_mode.is_none());
    let _ = std::fs::remove_dir_all(dir);

    let dir = temp_dir("parent start broken");
    let mut app = app_with(&dir, &format!("Plan uuid:{PLAN}\nCopy uuid:{PLAN}\n"));
    app.start_move(0, false);
    assert!(app.move_mode.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_drag_keeps_the_sub_item_mode_and_waits_for_a_free_mode() {
    let dir = temp_dir("parent drag start");
    let mut app = app_with(&dir, &tree());
    app.start_sub_items(0);
    app.start_move(1, true);
    assert_eq!(app.moved_item(), Some(1));
    assert!(app.move_mode.as_ref().is_some_and(|mode| mode.drag));
    assert!(app.sub_item_mode.is_some());

    // Not while a drag or a pick is on.
    app.start_move(3, true);
    assert_eq!(app.moved_item(), Some(1));
    app.move_mode = None;
    app.start_move(2, false);
    app.start_move(3, true);
    assert_eq!(app.moved_item(), Some(2));
    assert!(app.move_mode.as_ref().is_some_and(|mode| !mode.drag));
    let _ = std::fs::remove_dir_all(dir);

    let dir = temp_dir("parent drag broken");
    let mut app = app_with(&dir, &format!("Plan uuid:{PLAN}\nCopy uuid:{PLAN}\n"));
    app.start_move(0, true);
    assert!(app.move_mode.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_drop_moves_the_item_and_ends_the_drag_and_the_sub_item_mode() {
    let dir = temp_dir("parent drop");
    let mut app = app_with(&dir, &tree());
    app.start_sub_items(0);

    app.start_move(3, true);
    app.pick_parent(0);

    assert!(app.move_mode.is_none());
    assert!(app.sub_item_mode.is_none());
    assert!(app.file().unwrap().pending.is_empty());
    let other = app
        .library()
        .unwrap()
        .items
        .iter()
        .find(|i| i.description == "Other");
    assert_eq!(other.unwrap().sub, Some(PLAN));
    assert!(on_disk(&dir).contains(&format!("Other sub:{PLAN}\n")));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_drop_on_the_present_parent_ends_the_drag_changes_nothing_and_keeps_the_sub_item_mode() {
    let dir = temp_dir("parent drop present");
    let mut app = app_with(&dir, &tree());
    app.start_sub_items(0);

    app.start_move(1, true);
    app.pick_parent(0);

    assert!(app.move_mode.is_none());
    assert!(app.sub_item_mode.is_some());
    assert!(app.file().unwrap().pending.is_empty());
    assert_eq!(on_disk(&dir), tree());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pick_under_a_parent_without_a_uuid_gives_it_one_and_the_next_pick_names_the_same() {
    let dir = temp_dir("parent pick");
    let mut app = app_with(
        &dir,
        &format!("Plan\nOne uuid:{STEP}\nTwo\nKid sub:{STEP}\n"),
    );

    app.start_move(1, false);
    app.pick_parent(0);
    assert!(app.move_mode.is_none());
    app.start_move(2, false);
    app.pick_parent(0);

    let items = &app.library().unwrap().items;
    let uuid = items[0].uuid.expect("the parent has a uuid");
    assert_eq!(items[1].sub, Some(uuid));
    assert_eq!(items[2].sub, Some(uuid));
    assert_eq!(items[3].sub, Some(STEP));
    assert_eq!(
        on_disk(&dir),
        format!("Plan uuid:{uuid}\nOne uuid:{STEP} sub:{uuid}\nTwo sub:{uuid}\nKid sub:{STEP}\n")
    );
    assert!(app.file().unwrap().pending.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pick_of_the_present_parent_ends_the_mode_and_changes_nothing() {
    let dir = temp_dir("parent present");
    let mut app = app_with(&dir, &tree());

    app.start_move(1, false);
    app.pick_parent(0);

    assert!(app.move_mode.is_none());
    assert!(app.file().unwrap().pending.is_empty());
    assert_eq!(on_disk(&dir), tree());
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
fn a_pick_that_cannot_be_the_parent_changes_nothing_and_leaves_the_mode_on(
    #[values(1, 2, 4, 99)] parent: usize,
) {
    let dir = temp_dir("parent refused");
    let mut app = app_with(&dir, &tree());
    app.start_move(1, false);

    // The item itself, an item below it, a done item and an index out of bounds.
    app.pick_parent(parent);
    assert_eq!(app.moved_item(), Some(1), "{parent}");

    assert_eq!(on_disk(&dir), tree());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_pick_mode_ends_with_another_tab_and_with_a_reload_that_changes_or_removes_the_item() {
    let dir = temp_dir("parent end");
    let mut app = app_with(&dir, "Plan\nOne\n");

    app.start_move(1, false);
    let path = app.active.clone().unwrap();
    app.switch(&path);
    assert_eq!(app.moved_item(), None);

    app.start_move(1, false);
    rewrite(&mut app, &dir, "Plan\nOne, edited elsewhere\n");
    assert_eq!(app.moved_item(), None);

    app.start_move(1, false);
    rewrite(&mut app, &dir, "Plan\n");
    assert_eq!(app.moved_item(), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_reload_that_renumbers_keeps_the_mode_and_the_next_pick_moves_the_same_item() {
    let dir = temp_dir("parent renumber");
    let mut app = app_with(&dir, "Plan\nOne\n");
    app.start_move(1, false);

    rewrite(&mut app, &dir, "First\nPlan\nOne\n");
    assert_eq!(app.moved_item(), Some(2));
    app.pick_parent(1);

    let items = &app.library().unwrap().items;
    let uuid = items[1].uuid.expect("the parent has a uuid");
    assert_eq!(items[2].sub, Some(uuid));
    assert_eq!(items[0].sub, None);
    assert!(app.move_mode.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_collapsed_parent_is_still_collapsed_after_the_pick() {
    let dir = temp_dir("parent collapsed");
    let mut app = app_with(&dir, &format!("Plan uuid:{PLAN}\nKid sub:{PLAN}\nOne\n"));
    app.toggle_collapsed(0);

    app.start_move(2, false);
    app.pick_parent(0);

    assert!(app.file().unwrap().collapsed.contains(&PLAN));
    assert_eq!(app.library().unwrap().items[2].sub, Some(PLAN));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_move_made_on_a_file_another_program_wrote_is_redone_on_what_it_wrote() {
    let dir = temp_dir("parent outside");
    let mut app = app_with(&dir, "Plan\nOne\n");
    app.start_move(1, false);
    std::fs::write(dir.join("todo.txt"), "Plan\nOne\nFrom outside\n").unwrap();

    app.pick_parent(0);

    assert_eq!(errors(&app), Vec::<&str>::new());
    let lines = file_lines(&dir);
    let uuid = app.library().unwrap().items[0].uuid.expect("a uuid");
    assert_eq!(
        lines,
        [
            format!("Plan uuid:{uuid}"),
            format!("One sub:{uuid}"),
            "From outside".to_owned()
        ]
    );
    let _ = std::fs::remove_dir_all(dir);
}
