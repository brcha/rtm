use super::*;
use rstest::rstest;

const PARENT: &str = "00000000-0000-0000-0000-000000000001";
const OTHER: &str = "00000000-0000-0000-0000-000000000002";

/// Pushes the lines as loaded: `add_item` would stamp creation dates on them.
fn library(lines: &[String]) -> TodoLibrary {
    let mut lib = TodoLibrary::new("dummy.txt".to_string());
    lib.items
        .extend(lines.iter().map(|line| line.parse().unwrap()));
    lib
}

fn lines(lib: &TodoLibrary) -> Vec<String> {
    lib.items.iter().map(ToString::to_string).collect()
}

/// Two items with `PARENT`, each a candidate parent of the two sub-items.
fn repeated_parent() -> TodoLibrary {
    library(&[
        format!("Clean the house uuid:{PARENT}"),
        format!("Vacuum sub:{PARENT}"),
        format!("Copied line uuid:{PARENT}"),
        format!("Dust sub:{PARENT}"),
    ])
}

#[rstest]
#[case::without_uuids(vec!["Buy milk".to_string(), "Buy bread".to_string()])]
#[case::two_different_uuids(vec![
    format!("Buy milk uuid:{PARENT}"),
    format!("Buy bread uuid:{OTHER}"),
])]
fn unique_uuids_are_not_repeated(#[case] file: Vec<String>) {
    let mut lib = library(&file);
    assert_eq!(lib.repeated_uuids(), Vec::<Vec<usize>>::new());
    assert_eq!(lib.remove_repeated_uuids(), Vec::<usize>::new());
}

#[test]
fn repeated_uuids_are_grouped_and_ordered_by_first_item() {
    let lib = library(&[
        format!("A uuid:{OTHER}"),
        format!("B uuid:{PARENT}"),
        format!("C uuid:{OTHER}"),
        format!("D uuid:{PARENT}"),
        format!("E uuid:{PARENT}"),
    ]);
    assert_eq!(lib.repeated_uuids(), [vec![0, 2], vec![1, 3, 4]]);
}

#[test]
fn a_sub_tag_does_not_repeat_a_uuid() {
    let lib = library(&[
        format!("Clean the house uuid:{PARENT}"),
        format!("Vacuum sub:{PARENT}"),
        format!("Dust sub:{PARENT}"),
    ]);
    assert_eq!(lib.repeated_uuids(), Vec::<Vec<usize>>::new());
}

#[test]
fn the_first_item_keeps_a_repeated_uuid() {
    let mut lib = library(&[
        format!("Clean the house uuid:{PARENT}"),
        format!("(B) 2026-01-05 Water +garden uuid:{PARENT} due:2026-01-10"),
        format!("x 2026-01-06 2026-01-05 Dust uuid:{PARENT} pri:A"),
    ]);
    assert_eq!(lib.remove_repeated_uuids(), [1, 2]);
    assert_eq!(
        lines(&lib),
        [
            format!("Clean the house uuid:{PARENT}"),
            "(B) 2026-01-05 Water +garden due:2026-01-10".to_string(),
            "x 2026-01-06 2026-01-05 Dust pri:A".to_string(),
        ]
    );
}

#[test]
fn removing_repeated_uuids_keeps_the_sub_links() {
    let mut lib = library(&[
        format!("Clean the house uuid:{PARENT}"),
        format!("Vacuum uuid:{OTHER} sub:{PARENT}"),
        format!("Copied sub-item uuid:{OTHER} sub:{PARENT}"),
        format!("Dust sub:{OTHER}"),
    ]);
    assert_eq!(lib.remove_repeated_uuids(), [2]);
    assert_eq!(
        lines(&lib),
        [
            format!("Clean the house uuid:{PARENT}"),
            format!("Vacuum uuid:{OTHER} sub:{PARENT}"),
            format!("Copied sub-item sub:{PARENT}"),
            format!("Dust sub:{OTHER}"),
        ]
    );
}

#[test]
fn after_the_fix_only_the_first_item_has_the_sub_items() {
    let mut lib = repeated_parent();
    lib.remove_repeated_uuids();
    let mut without_first = lib.clone();
    assert_eq!(without_first.remove_item(0).map(|r| r.len()), Some(3));
    assert_eq!(lines(&without_first), ["Copied line"]);
    assert_eq!(lib.remove_item(2).map(|r| r.len()), Some(1));
    assert_eq!(lib.item_count(), 3);
}

#[test]
fn a_second_fix_changes_nothing() {
    let mut lib = repeated_parent();
    assert_eq!(lib.remove_repeated_uuids(), [2]);
    let fixed = lib.clone();
    assert_eq!(lib.remove_repeated_uuids(), Vec::<usize>::new());
    assert_eq!(lib.repeated_uuids(), Vec::<Vec<usize>>::new());
    assert_eq!(lib, fixed);
}
