use super::*;

const UUID: &str = "uuid:00000000-0000-0000-0000-000000000001";
const SUB: &str = "sub:00000000-0000-0000-0000-000000000002";

fn item(line: &str) -> TodoItem {
    line.parse().unwrap()
}

#[test]
fn add_names_the_line() {
    assert_eq!(
        Change::Add(item("Pay rent")).to_string(),
        "rtm: add Pay rent"
    );
}

#[test]
fn complete_names_the_line() {
    assert_eq!(
        Change::Complete(item("(A) Pay rent +home")).to_string(),
        "rtm: complete (A) Pay rent +home"
    );
}

#[test]
fn complete_items_counts() {
    assert_eq!(
        Change::CompleteItems(3).to_string(),
        "rtm: complete 3 items"
    );
}

#[test]
fn uncomplete_keeps_the_done_mark_and_dates() {
    assert_eq!(
        Change::Uncomplete(item("x 2026-12-19 2026-12-01 Pay bill")).to_string(),
        "rtm: uncomplete x 2026-12-19 2026-12-01 Pay bill"
    );
}

#[test]
fn edit_names_the_line() {
    assert_eq!(
        Change::Edit(item("Pay rent")).to_string(),
        "rtm: edit Pay rent"
    );
}

#[test]
fn delete_names_the_line() {
    assert_eq!(
        Change::Delete(item("Pay rent")).to_string(),
        "rtm: delete Pay rent"
    );
}

#[test]
fn move_names_the_line() {
    assert_eq!(
        Change::Move(item("Pay rent")).to_string(),
        "rtm: move Pay rent"
    );
}

#[test]
fn move_from_names_the_other_file() {
    let change = Change::MoveFrom {
        item: item("Pay rent"),
        from: "work.txt".to_owned(),
    };
    assert_eq!(change.to_string(), "rtm: move Pay rent from work.txt");
}

#[test]
fn move_to_names_the_other_file() {
    let change = Change::MoveTo {
        item: item("Pay rent"),
        to: "work.txt".to_owned(),
    };
    assert_eq!(change.to_string(), "rtm: move Pay rent to work.txt");
}

#[test]
fn archive_of_one_item_names_the_description_only() {
    let change = Change::Archive(vec![item("x 2026-12-19 2026-12-01 Pay bill +home")]);
    assert_eq!(change.to_string(), "rtm: archive Pay bill");
}

#[test]
fn archive_of_several_items_counts() {
    let change = Change::Archive(vec![item("x Pay bill"), item("x Buy milk")]);
    assert_eq!(change.to_string(), "rtm: archive 2 items");
}

#[test]
fn remove_repeated_uuids_has_a_fixed_message() {
    assert_eq!(
        Change::RemoveRepeatedUuids.to_string(),
        "rtm: remove repeated uuids"
    );
}

#[test]
fn remove_link_cycles_has_a_fixed_message() {
    assert_eq!(
        Change::RemoveLinkCycles.to_string(),
        "rtm: remove link cycles"
    );
}

#[test]
fn remove_missing_parents_has_a_fixed_message() {
    assert_eq!(
        Change::RemoveMissingParents.to_string(),
        "rtm: remove missing parents"
    );
}

#[test]
fn outside_changes_has_a_fixed_message() {
    assert_eq!(
        Change::OutsideChanges.to_string(),
        "rtm: commit outside changes"
    );
}

#[test]
fn track_names_the_file_without_its_directories() {
    let change = Change::Track(PathBuf::from("some/dir/todo.txt"));
    assert_eq!(change.to_string(), "rtm: track todo.txt");
}

#[test]
fn remove_names_the_file_without_its_directories() {
    let change = Change::Remove(PathBuf::from("some/dir/todo.txt"));
    assert_eq!(change.to_string(), "rtm: remove todo.txt");
}

#[test]
fn an_item_prints_without_its_links_and_keeps_the_rest() {
    let line = format!("(B) 2026-12-01 Pay rent +home @bank due:2026-12-31 {UUID} {SUB}");
    assert_eq!(
        Change::Edit(item(&line)).to_string(),
        "rtm: edit (B) 2026-12-01 Pay rent +home @bank due:2026-12-31"
    );
}
