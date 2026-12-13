use super::support_tests::{library, lines};
use super::*;

const A: Uuid = Uuid::from_u128(1);
const B: Uuid = Uuid::from_u128(2);
const C: Uuid = Uuid::from_u128(3);
const MISSING: Uuid = Uuid::from_u128(4);

/// `tree_order`'s rows as (index, depth), after checking that they hold exactly `indices`.
fn rows(lib: &TodoLibrary, indices: &[usize]) -> Vec<(usize, usize)> {
    let rows = lib.tree_order(indices);
    let mut held: Vec<usize> = rows.iter().map(|row| row.index).collect();
    held.sort_unstable();
    let mut given = indices.to_vec();
    given.sort_unstable();
    assert_eq!(held, given);
    rows.into_iter().map(|row| (row.index, row.depth)).collect()
}

fn three_levels() -> TodoLibrary {
    library(&[
        format!("Root uuid:{A}"),
        format!("Middle uuid:{B} sub:{A}"),
        format!("Leaf sub:{B}"),
        "Other".to_string(),
    ])
}

fn cycle_with_an_item_below() -> TodoLibrary {
    library(&[
        format!("First uuid:{A} sub:{B}"),
        format!("Second uuid:{B} sub:{A}"),
        format!("Below sub:{A}"),
    ])
}

#[test]
fn parents_follow_the_links_whatever_the_line_order() {
    let lib = library(&[
        format!("Leaf sub:{B}"),
        format!("Root uuid:{A}"),
        format!("Middle uuid:{B} sub:{A}"),
    ]);
    assert_eq!(lib.parents(), [Some(2), None, Some(1)]);
}

#[test]
fn a_missing_parent_leaves_the_item_at_the_top_and_its_line_alone() {
    let original = format!("Orphan sub:{MISSING}");
    let lib = library(&[&original]);
    assert_eq!(lib.parents(), [None]);
    assert_eq!(rows(&lib, &[0]), [(0, 0)]);
    assert_eq!(lines(&lib), [original]);
}

#[test]
fn the_first_of_two_items_with_one_uuid_is_the_parent() {
    let lib = library(&[
        format!("First uuid:{A}"),
        format!("Second uuid:{A}"),
        format!("Child sub:{A}"),
        format!("Names itself uuid:{A} sub:{A}"),
    ]);
    assert_eq!(lib.parents(), [None, None, Some(0), Some(0)]);
    assert_eq!(rows(&lib, &[1, 0, 2]), [(1, 0), (0, 0), (2, 1)]);
}

#[test]
fn every_item_on_a_cycle_is_at_the_top() {
    let lib = library(&[
        format!("First uuid:{A} sub:{B}"),
        format!("Second uuid:{B} sub:{A}"),
        format!("Names itself uuid:{C} sub:{C}"),
    ]);
    assert_eq!(lib.parents(), [None, None, None]);
}

#[test]
fn an_item_below_a_cycle_keeps_its_parent() {
    let lib = cycle_with_an_item_below();
    assert_eq!(lib.parents(), [None, None, Some(0)]);
    assert_eq!(rows(&lib, &[2, 1, 0]), [(1, 0), (0, 0), (2, 1)]);
}

#[test]
fn a_chain_into_a_cycle_loses_only_the_links_of_the_cycle() {
    let lib = library(&[
        format!("Tail sub:{C}"),
        format!("Link uuid:{C} sub:{A}"),
        format!("First uuid:{A} sub:{B}"),
        format!("Second uuid:{B} sub:{A}"),
    ]);
    assert_eq!(lib.parents(), [Some(1), Some(2), None, None]);
}

#[test]
fn a_list_without_links_keeps_its_order() {
    let lib = library(&["a", "b", "c"]);
    assert_eq!(rows(&lib, &[2, 0, 1]), [(2, 0), (0, 0), (1, 0)]);
}

#[test]
fn a_tree_is_listed_depth_first_in_the_given_order() {
    let lib = library(&[
        format!("Root uuid:{A}"),
        format!("Child one sub:{A}"),
        format!("Child two uuid:{B} sub:{A}"),
        format!("Grandchild sub:{B}"),
        "Other".to_string(),
    ]);
    assert_eq!(
        rows(&lib, &[4, 3, 2, 1, 0]),
        [(4, 0), (0, 0), (2, 1), (3, 2), (1, 1)]
    );
}

#[test]
fn a_sub_item_written_before_its_parent_follows_it() {
    let lib = library(&[format!("Child sub:{A}"), format!("Root uuid:{A}")]);
    assert_eq!(rows(&lib, &[0, 1]), [(1, 0), (0, 1)]);
}

#[test]
fn sub_items_of_an_unlisted_parent_follow_the_nearest_listed_ancestor() {
    let lib = three_levels();
    assert_eq!(rows(&lib, &[2, 3, 0]), [(3, 0), (0, 0), (2, 1)]);
    assert_eq!(rows(&lib, &[2, 3]), [(2, 0), (3, 0)]);
}

#[test]
fn added_sub_items_make_a_tree() {
    let mut lib = library(&["Root", "Other"]);
    lib.add_sub_item(0, "Middle".parse().unwrap(), Some(A))
        .unwrap();
    lib.add_sub_item(2, "Leaf".parse().unwrap(), Some(B))
        .unwrap();
    assert_eq!(rows(&lib, &[0, 1, 2, 3]), [(0, 0), (2, 1), (3, 2), (1, 0)]);
}
