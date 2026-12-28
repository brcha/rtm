use super::support_tests::{library, lines};
use super::*;
use rstest::rstest;

const A: &str = "00000000-0000-0000-0000-000000000001";
const B: &str = "00000000-0000-0000-0000-000000000002";
const C: &str = "00000000-0000-0000-0000-000000000003";
const D: &str = "00000000-0000-0000-0000-000000000004";
const E: &str = "00000000-0000-0000-0000-000000000005";
const F: &str = "00000000-0000-0000-0000-000000000006";
const GONE: &str = "00000000-0000-0000-0000-0000000000a1";
const GONE_TOO: &str = "00000000-0000-0000-0000-0000000000a2";

/// Three items name a uuid no item has, among a linked tree; one item hangs under one of them.
fn missing_among_a_tree() -> TodoLibrary {
    library(&[
        format!("Root uuid:{A}"),
        format!("(A) 2026-01-01 Lost +home due:2026-02-01 sub:{GONE}"),
        format!("Child sub:{A}"),
        format!("x 2026-01-03 2026-01-02 Done pri:B sub:{GONE_TOO}"),
        format!("Parent of a lost one uuid:{B} sub:{GONE}"),
        format!("Under it sub:{B}"),
        "Plain".to_string(),
    ])
}

#[rstest]
#[case::without_links(vec!["Buy milk".to_string(), "Buy bread".to_string()])]
#[case::a_chain(vec![
    format!("Root uuid:{A}"),
    format!("Middle uuid:{B} sub:{A}"),
    format!("Leaf sub:{B}"),
])]
#[case::an_item_naming_itself(vec![format!("Names itself uuid:{A} sub:{A}")])]
#[case::a_cycle(vec![
    format!("First uuid:{A} sub:{B}"),
    format!("Second uuid:{B} sub:{A}"),
])]
#[case::a_repeated_uuid(vec![
    format!("Repeats uuid:{A}"),
    format!("Repeats uuid:{A}"),
    format!("Below sub:{A}"),
])]
fn a_file_without_a_missing_parent_reports_none_and_is_not_changed(#[case] file: Vec<String>) {
    let original = library(&file);
    let mut lib = original.clone();
    assert_eq!(lib.missing_parents(), Vec::<usize>::new());
    assert_eq!(lib.remove_missing_parents(), Vec::<usize>::new());
    assert_eq!(lib, original);
}

#[test]
fn the_items_naming_a_uuid_no_item_has_are_reported_ascending() {
    let lib = missing_among_a_tree();
    assert_eq!(lib.missing_parents(), [1, 3, 4]);
}

#[test]
fn the_removal_takes_only_the_sub_tag_off_each_reported_item() {
    let mut lib = missing_among_a_tree();
    let before = lines(&lib);
    let parents = lib.parents();
    assert_eq!(lib.remove_missing_parents(), [1, 3, 4]);
    assert_eq!(
        lines(&lib),
        [
            before[0].clone(),
            "(A) 2026-01-01 Lost +home due:2026-02-01".to_string(),
            before[2].clone(),
            "x 2026-01-03 2026-01-02 Done pri:B".to_string(),
            format!("Parent of a lost one uuid:{B}"),
            before[5].clone(),
            before[6].clone(),
        ]
    );
    assert_eq!(lib.parents(), parents);
    assert_eq!(lib.missing_parents(), Vec::<usize>::new());
}

#[test]
fn a_second_removal_changes_nothing() {
    let mut lib = missing_among_a_tree();
    lib.remove_missing_parents();
    let fixed = lib.clone();
    assert_eq!(lib.remove_missing_parents(), Vec::<usize>::new());
    assert_eq!(lib, fixed);
}

#[test]
fn the_three_problems_are_reported_and_fixed_independently() {
    // A repeated uuid on 0 and 1, a cycle of 2 and 3, a missing parent on 4.
    let mut lib = library(&[
        format!("Holder uuid:{A}"),
        format!("Repeat uuid:{A}"),
        format!("Cycle one uuid:{C} sub:{D}"),
        format!("Cycle two uuid:{D} sub:{C}"),
        format!("Lost sub:{GONE}"),
        format!("Below sub:{A}"),
    ]);
    let missing = lib.missing_parents();
    let repeated = lib.repeated_uuids();
    let cycles = lib.link_cycles();
    assert_eq!(missing, [4]);
    assert_eq!(repeated, [vec![0, 1]]);
    assert_eq!(cycles, [vec![2, 3]]);

    let mut fixed = lib.clone();
    fixed.remove_repeated_uuids();
    assert_eq!(fixed.missing_parents(), missing);
    fixed.remove_link_cycles();
    assert_eq!(fixed.missing_parents(), missing);

    lib.remove_missing_parents();
    assert_eq!(lib.repeated_uuids(), repeated);
    assert_eq!(lib.link_cycles(), cycles);
}

#[test]
fn an_item_below_a_cycle_or_a_missing_parent_is_not_reported() {
    let lib = library(&[
        format!("First uuid:{E} sub:{F}"),
        format!("Second uuid:{F} sub:{E}"),
        format!("Below the cycle sub:{E}"),
        format!("Lost uuid:{B} sub:{GONE}"),
        format!("Below the lost one sub:{B}"),
    ]);
    assert_eq!(lib.missing_parents(), [3]);
}
