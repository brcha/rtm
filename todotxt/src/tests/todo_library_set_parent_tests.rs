use super::support_tests::{library, lines};
use super::*;
use rstest::rstest;

const TRIP: Uuid = Uuid::from_u128(1);
const HOTEL: Uuid = Uuid::from_u128(2);
const PASSED: Uuid = Uuid::from_u128(3);
const OTHER: Uuid = Uuid::from_u128(4);
const DEPOSIT: Uuid = Uuid::from_u128(5);
const DONE: Uuid = Uuid::from_u128(6);
const WASH: Uuid = Uuid::from_u128(7);

/// A sub-item precedes its parent, and the moved line has words around its tags.
fn trip_lines() -> Vec<String> {
    vec![
        format!("Plan the trip uuid:{TRIP}"),
        format!("Pay the deposit sub:{HOTEL}"),
        format!("(B) 2026-01-05 Book the hotel uuid:{HOTEL} sub:{TRIP} due:2026-02-01"),
        "Clean the house".to_string(),
    ]
}

/// After an accepted move: no link problem, and every item survives a print and a parse.
fn assert_consistent(lib: &TodoLibrary) {
    assert_eq!(lib.link_cycles(), Vec::<Vec<usize>>::new());
    assert_eq!(lib.missing_parents(), Vec::<usize>::new());
    assert_eq!(lib.repeated_uuids(), Vec::<Vec<usize>>::new());
    for held in &lib.items {
        assert_eq!(held, &held.to_string().parse::<TodoItem>().unwrap());
    }
}

fn rows(lib: &TodoLibrary) -> Vec<(usize, usize)> {
    let all: Vec<usize> = (0..lib.items.len()).collect();
    lib.tree_order(&all)
        .iter()
        .map(|row| (row.index, row.depth))
        .collect()
}

#[test]
fn a_parent_without_a_uuid_gets_the_passed_one() {
    let mut lib = library(&trip_lines());
    assert_eq!(lib.set_parent(2, Some(3), Some(PASSED)), Ok(Some(PASSED)));
    let mut expected = trip_lines();
    expected[2] = format!("(B) 2026-01-05 Book the hotel uuid:{HOTEL} sub:{PASSED} due:2026-02-01");
    expected[3] = format!("Clean the house uuid:{PASSED}");
    assert_eq!(lines(&lib), expected);
    assert_eq!(rows(&lib), [(0, 0), (3, 0), (2, 1), (1, 2)]);
    assert_consistent(&lib);
}

#[test]
fn a_parent_with_a_uuid_keeps_it_and_ignores_the_passed_one() {
    let mut lib = library(&trip_lines());
    assert_eq!(lib.set_parent(3, Some(0), Some(PASSED)), Ok(Some(TRIP)));
    let mut expected = trip_lines();
    expected[3] = format!("Clean the house sub:{TRIP}");
    assert_eq!(lines(&lib), expected);
    assert_consistent(&lib);
}

#[test]
fn without_a_passed_uuid_the_parent_gets_a_new_one_and_a_redo_gives_the_same_file() {
    let mut first = library(&trip_lines());
    let mut again = first.clone();
    let given = first.set_parent(2, Some(3), None).unwrap().unwrap();
    assert_eq!(first.items[3].uuid, Some(given));
    assert_eq!(again.set_parent(2, Some(3), Some(given)), Ok(Some(given)));
    assert_eq!(lines(&again), lines(&first));
    assert_consistent(&first);
}

#[test]
fn an_item_moves_to_the_top_level_with_what_is_below_it() {
    let mut lib = library(&trip_lines());
    assert_eq!(lib.set_parent(2, None, Some(PASSED)), Ok(None));
    let mut expected = trip_lines();
    expected[2] = format!("(B) 2026-01-05 Book the hotel uuid:{HOTEL} due:2026-02-01");
    assert_eq!(lines(&lib), expected);
    assert_eq!(rows(&lib), [(0, 0), (2, 0), (1, 1), (3, 0)]);
    assert_consistent(&lib);
}

#[test]
fn a_sub_which_names_no_item_comes_off_at_the_top_level() {
    let mut lib = library(&["Orphan sub:00000000-0000-0000-0000-0000000000ff"]);
    assert_eq!(lib.missing_parents(), [0]);
    assert_eq!(lib.set_parent(0, None, None), Ok(None));
    assert_eq!(lines(&lib), ["Orphan"]);
    assert_consistent(&lib);
}

#[test]
fn an_item_moves_one_level_up() {
    let mut lib = library(&trip_lines());
    assert_eq!(lib.set_parent(1, Some(0), None), Ok(Some(TRIP)));
    let mut expected = trip_lines();
    expected[1] = format!("Pay the deposit sub:{TRIP}");
    assert_eq!(lines(&lib), expected);
    assert_eq!(rows(&lib), [(0, 0), (1, 1), (2, 1), (3, 0)]);
    assert_consistent(&lib);
}

#[test]
fn a_move_to_where_the_item_is_changes_nothing() {
    let original = library(&trip_lines());
    let mut lib = original.clone();
    assert_eq!(lib.set_parent(2, Some(0), Some(PASSED)), Ok(Some(TRIP)));
    assert_eq!(lib.set_parent(3, None, None), Ok(None));
    assert_eq!(lib, original);
    assert_eq!(lines(&lib), trip_lines());
    assert_consistent(&lib);
}

#[test]
fn done_items_below_go_with_the_item() {
    let done = format!("x 2026-01-06 2026-01-05 Tip the staff sub:{HOTEL}");
    let mut original = trip_lines();
    original.push(done.clone());
    let mut lib = library(&original);
    assert_eq!(lib.set_parent(2, Some(3), Some(PASSED)), Ok(Some(PASSED)));
    assert_eq!(lines(&lib)[4], done);
    assert_eq!(rows(&lib), [(0, 0), (3, 0), (2, 1), (1, 2), (4, 2)]);
    assert_consistent(&lib);
}

#[rstest]
#[case(20, Some(0), None, SetParentError::OutOfBounds)]
#[case(20, None, None, SetParentError::OutOfBounds)]
#[case(
    3,
    Some(20),
    None,
    SetParentError::Parent(AddSubItemError::OutOfBounds)
)]
#[case(5, Some(3), None, SetParentError::DoneItem)]
#[case(5, None, None, SetParentError::DoneItem)]
#[case(5, Some(0), None, SetParentError::DoneItem)]
#[case(11, None, None, SetParentError::DoneItem)]
#[case(2, Some(2), None, SetParentError::OwnTree)]
#[case(2, Some(1), None, SetParentError::OwnTree)]
#[case(2, Some(4), None, SetParentError::OwnTree)]
#[case(4, Some(4), None, SetParentError::OwnTree)]
#[case(3, Some(6), None, SetParentError::Parent(AddSubItemError::DoneParent))]
#[case(7, Some(6), None, SetParentError::Parent(AddSubItemError::DoneParent))]
#[case(
    0,
    Some(3),
    Some(OTHER),
    SetParentError::Parent(AddSubItemError::UuidInUse)
)]
#[case(
    0,
    Some(10),
    Some(PASSED),
    SetParentError::Parent(AddSubItemError::LinkCycle)
)]
fn a_refused_call_leaves_the_library_as_it_was(
    #[case] index: usize,
    #[case] new_parent: Option<usize>,
    #[case] uuid: Option<Uuid>,
    #[case] refusal: SetParentError,
) {
    let original = library(&[
        format!("Plan the trip uuid:{TRIP}"),
        format!("Pay the deposit uuid:{DEPOSIT} sub:{HOTEL}"),
        format!("Book the hotel uuid:{HOTEL} sub:{TRIP}"),
        "Clean the house".to_string(),
        format!("Count the tip sub:{DEPOSIT}"),
        format!("x 2026-01-05 Old chore sub:{TRIP}"),
        format!("x 2026-01-05 Old parent uuid:{DONE}"),
        format!("Under it sub:{DONE}"),
        format!("Other uuid:{OTHER}"),
        format!("Wash uuid:{WASH} sub:{PASSED}"),
        format!("Rinse sub:{WASH}"),
        "x 2026-01-05 Old top".to_string(),
    ]);
    let mut lib = original.clone();
    assert_eq!(
        lib.set_parent(index, new_parent, uuid),
        Err(refusal),
        "item {index} under {new_parent:?}, uuid {uuid:?}"
    );
    assert_eq!(lib, original);
    assert_eq!(lines(&lib), lines(&original));
}

#[test]
fn a_move_within_a_cycle_is_refused_as_the_own_tree() {
    let original = library(&[
        format!("First uuid:{TRIP} sub:{HOTEL}"),
        format!("Second uuid:{HOTEL} sub:{TRIP}"),
    ]);
    let mut lib = original.clone();
    assert_eq!(
        lib.set_parent(0, Some(1), None),
        Err(SetParentError::OwnTree)
    );
    assert_eq!(lib, original);
    assert_eq!(lib.link_cycles(), [vec![0, 1]]);
}

#[test]
fn the_possible_parents_of_a_sub_item_are_its_parent_and_the_open_items_outside_its_tree() {
    let mut lines = trip_lines();
    lines.push(format!("x 2026-01-05 Old chore sub:{TRIP}"));
    lines.push(format!("Tip the staff sub:{HOTEL}"));
    let lib = library(&lines);
    assert_eq!(lib.possible_parents(2), [0, 3]);
    assert_eq!(lib.possible_parents(0), [3]);
    assert_eq!(lib.possible_parents(3), [0, 1, 2, 5]);
}

#[test]
fn a_done_item_and_an_index_out_of_bounds_have_no_possible_parents() {
    let mut lines = trip_lines();
    lines.push("x 2026-01-05 Old chore".to_string());
    let lib = library(&lines);
    assert_eq!(lib.possible_parents(4), Vec::<usize>::new());
    assert_eq!(lib.possible_parents(20), Vec::<usize>::new());
}

#[test]
fn the_possible_parents_are_what_set_parent_accepts() {
    let lib = library(&[
        format!("Plan the trip uuid:{TRIP}"),
        format!("Pay the deposit uuid:{DEPOSIT} sub:{HOTEL}"),
        format!("Book the hotel uuid:{HOTEL} sub:{TRIP}"),
        "Clean the house".to_string(),
        format!("Count the tip sub:{DEPOSIT}"),
        format!("x 2026-01-05 Old chore sub:{TRIP}"),
        format!("x 2026-01-05 Old parent uuid:{DONE}"),
        format!("Under it sub:{DONE}"),
        "x 2026-01-05 Old top".to_string(),
    ]);
    for index in 0..lib.items.len() {
        let possible = lib.possible_parents(index);
        for parent in 0..lib.items.len() {
            assert_eq!(
                possible.contains(&parent),
                lib.clone().set_parent(index, Some(parent), None).is_ok(),
                "item {index} under {parent}"
            );
        }
    }
}
