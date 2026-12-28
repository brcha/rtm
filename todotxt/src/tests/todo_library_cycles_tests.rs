use super::support_tests::{library, lines};
use super::*;
use rstest::rstest;

const A: &str = "00000000-0000-0000-0000-000000000001";
const B: &str = "00000000-0000-0000-0000-000000000002";
const C: &str = "00000000-0000-0000-0000-000000000003";
const D: &str = "00000000-0000-0000-0000-000000000004";
const E: &str = "00000000-0000-0000-0000-000000000005";
const F: &str = "00000000-0000-0000-0000-000000000006";

/// A chain into a cycle of two, and a sub-item of one of its members.
fn cycle_with_items_around() -> TodoLibrary {
    library(&[
        format!("Tail sub:{C}"),
        format!("Link uuid:{C} sub:{A}"),
        format!("First uuid:{A} sub:{B}"),
        format!("Second uuid:{B} sub:{A}"),
        format!("Below sub:{B}"),
    ])
}

#[rstest]
#[case::without_links(vec!["Buy milk".to_string(), "Buy bread".to_string()])]
#[case::a_chain(vec![
    format!("Root uuid:{A}"),
    format!("Middle uuid:{B} sub:{A}"),
    format!("Leaf sub:{B}"),
])]
#[case::a_missing_parent(vec![format!("Orphan sub:{A}")])]
fn a_file_without_cycles_reports_none_and_is_not_changed(#[case] file: Vec<String>) {
    let original = library(&file);
    let mut lib = original.clone();
    assert_eq!(lib.link_cycles(), Vec::<Vec<usize>>::new());
    assert_eq!(lib.remove_link_cycles(), Vec::<usize>::new());
    assert_eq!(lib, original);
}

#[test]
fn cycles_of_one_two_and_three_items_are_reported_and_removed() {
    let mut lib = library(&[
        format!("Three, first uuid:{A} sub:{B}"),
        format!("Names itself uuid:{C} sub:{C}"),
        "Plain".to_string(),
        format!("Two, first uuid:{D} sub:{E}"),
        format!("Three, second uuid:{B} sub:{F}"),
        format!("Two, second uuid:{E} sub:{D}"),
        format!("Three, third uuid:{F} sub:{A}"),
    ]);
    assert_eq!(lib.link_cycles(), [vec![0, 4, 6], vec![1], vec![3, 5]]);
    assert_eq!(lib.remove_link_cycles(), [0, 1, 3, 4, 5, 6]);
    assert_eq!(lib.link_cycles(), Vec::<Vec<usize>>::new());
}

#[test]
fn groups_are_ordered_by_their_first_item_not_by_when_they_are_found() {
    let lib = library(&[
        format!("Leads in sub:{A}"),
        format!("Names itself uuid:{C} sub:{C}"),
        format!("First uuid:{A} sub:{B}"),
        format!("Second uuid:{B} sub:{A}"),
    ]);
    assert_eq!(lib.link_cycles(), [vec![1], vec![2, 3]]);
}

#[test]
fn links_into_and_below_a_cycle_stay() {
    let mut lib = cycle_with_items_around();
    let before = lines(&lib);
    let parents = lib.parents();
    assert_eq!(lib.link_cycles(), [vec![2, 3]]);
    assert_eq!(lib.remove_link_cycles(), [2, 3]);
    assert_eq!(
        lines(&lib),
        [
            before[0].clone(),
            before[1].clone(),
            format!("First uuid:{A}"),
            format!("Second uuid:{B}"),
            before[4].clone(),
        ]
    );
    assert_eq!(lib.parents(), parents);
}

#[test]
fn a_fixed_line_loses_only_its_sub_tag() {
    let mut lib = library(&[
        format!("(B) 2026-01-05 Water +garden uuid:{A} sub:{B} due:2026-01-10"),
        format!("x 2026-01-06 2026-01-05 Dust pri:A uuid:{B} sub:{A}"),
    ]);
    assert_eq!(lib.remove_link_cycles(), [0, 1]);
    assert_eq!(
        lines(&lib),
        [
            format!("(B) 2026-01-05 Water +garden uuid:{A} due:2026-01-10"),
            format!("x 2026-01-06 2026-01-05 Dust pri:A uuid:{B}"),
        ]
    );
}

#[test]
fn after_the_fix_a_delete_takes_only_what_is_below_the_item() {
    let mut lib = library(&[
        format!("First uuid:{A} sub:{B}"),
        format!("Second uuid:{B} sub:{A}"),
        format!("Below sub:{A}"),
    ]);
    lib.remove_link_cycles();
    let mut without_first = lib.clone();
    assert_eq!(without_first.remove_item(0).map(|r| r.len()), Some(2));
    assert_eq!(lines(&without_first), [format!("Second uuid:{B}")]);
    assert_eq!(lib.remove_item(1).map(|r| r.len()), Some(1));
    assert_eq!(lib.item_count(), 2);
}

#[test]
fn a_second_removal_changes_nothing() {
    let mut lib = cycle_with_items_around();
    lib.remove_link_cycles();
    let fixed = lib.clone();
    assert_eq!(lib.remove_link_cycles(), Vec::<usize>::new());
    assert_eq!(lib, fixed);
}

#[rstest]
#[case::the_holder_first(
    [format!("Holder uuid:{A}"), format!("Names its own uuid:{A} sub:{A}")],
    vec![]
)]
#[case::the_one_naming_its_own_first(
    [format!("Names its own uuid:{A} sub:{A}"), format!("Holder uuid:{A}")],
    vec![vec![0]]
)]
fn removing_repeated_uuids_leaves_the_cycles_as_they_were(
    #[case] file: [String; 2],
    #[case] cycles: Vec<Vec<usize>>,
) {
    let mut lib = library(&file);
    assert_eq!(lib.link_cycles(), cycles);
    assert_eq!(lib.remove_repeated_uuids(), [1]);
    assert_eq!(lib.link_cycles(), cycles);
}
