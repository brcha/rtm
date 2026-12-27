use super::support_tests::{library, lines};
use super::*;
use rstest::rstest;

const OWN: Uuid = Uuid::from_u128(1);
const PASSED: Uuid = Uuid::from_u128(2);
const OTHER: Uuid = Uuid::from_u128(3);

fn item(line: &str) -> TodoItem {
    line.parse().unwrap()
}

#[test]
fn a_parent_without_a_uuid_gets_the_passed_one() {
    let today = Local::now().date_naive();
    let parent = "(A) 2026-01-05 Clean the house +home due:2026-02-01";
    let mut lib = library(&[parent, "Other"]);
    assert_eq!(
        lib.add_sub_item(0, item("Vacuum"), Some(PASSED)),
        Ok(PASSED)
    );
    assert_eq!(
        lines(&lib),
        [
            format!("{parent} uuid:{PASSED}"),
            "Other".to_string(),
            format!("{today} Vacuum sub:{PASSED}"),
        ]
    );
    // Frontends find an item again by equality with what they read from the file.
    for held in &lib.items {
        assert_eq!(held, &item(&held.to_string()));
    }
}

#[test]
fn a_parent_without_a_uuid_gets_a_new_one_when_none_is_passed() {
    let mut lib = library(&["Clean the house"]);
    let given = lib.add_sub_item(0, item("Vacuum"), None).unwrap();
    assert_eq!(lib.items[0].uuid, Some(given));
    assert_eq!(lib.items[1].sub, Some(given));
    assert!(lib.repeated_uuids().is_empty());
}

#[test]
fn a_parent_with_a_uuid_keeps_it_for_every_sub_item() {
    let parent = format!("Clean the house uuid:{OWN}");
    let mut lib = library(&[&parent]);
    assert_eq!(lib.add_sub_item(0, item("Vacuum"), Some(PASSED)), Ok(OWN));
    assert_eq!(lib.add_sub_item(0, item("Dust"), None), Ok(OWN));
    assert_eq!(lib.items[0].to_string(), parent);
    assert_eq!(lib.items[1].sub, Some(OWN));
    assert_eq!(lib.items[2].sub, Some(OWN));
}

#[test]
fn a_redone_call_with_the_returned_uuid_gives_the_same_file() {
    let mut first = library(&["Clean the house"]);
    let mut again = first.clone();
    let given = first.add_sub_item(0, item("Vacuum"), None).unwrap();
    assert_eq!(
        again.add_sub_item(0, item("Vacuum"), Some(given)),
        Ok(given)
    );
    assert_eq!(again, first);
}

#[test]
fn a_sub_item_of_a_sub_item_makes_a_third_level() {
    let mut lib = library(&[
        format!("Clean the house uuid:{OWN}"),
        format!("Vacuum sub:{OWN}"),
        "Other".to_string(),
    ]);
    assert_eq!(
        lib.add_sub_item(1, item("Empty the bag"), Some(PASSED)),
        Ok(PASSED)
    );
    assert_eq!(lib.items[1].uuid, Some(PASSED));
    assert_eq!(lib.items[1].sub, Some(OWN));
    let removed = lib.remove_item(1).unwrap();
    let descriptions: Vec<&str> = removed.iter().map(|i| i.description.as_str()).collect();
    assert_eq!(descriptions, ["Vacuum", "Empty the bag"]);
}

#[rstest]
#[case(5, None, AddSubItemError::OutOfBounds)]
#[case(1, None, AddSubItemError::DoneParent)]
#[case(0, Some(OWN), AddSubItemError::UuidInUse)]
#[case(3, Some(PASSED), AddSubItemError::LinkCycle)]
#[case(4, Some(OWN), AddSubItemError::UuidInUse)]
fn a_refused_call_leaves_the_library_as_it_was(
    #[case] parent: usize,
    #[case] uuid: Option<Uuid>,
    #[case] refusal: AddSubItemError,
) {
    let original = library(&[
        "Clean the house".to_string(),
        "x 2026-01-05 Dust".to_string(),
        format!("Shop uuid:{OWN}"),
        format!("Wash sub:{PASSED}"),
        format!("Iron sub:{OWN}"),
    ]);
    let mut lib = original.clone();
    assert_eq!(
        lib.add_sub_item(parent, item("Milk"), uuid),
        Err(refusal),
        "parent {parent}, uuid {uuid:?}"
    );
    assert_eq!(lib, original);
}

#[test]
fn a_uuid_in_use_is_ignored_for_a_parent_with_its_own() {
    let mut lib = library(&[format!("Shop uuid:{OWN}"), format!("Cook uuid:{PASSED}")]);
    assert_eq!(lib.add_sub_item(1, item("Milk"), Some(OWN)), Ok(PASSED));
    assert_eq!(lib.items[2].sub, Some(PASSED));
}

#[test]
fn a_uuid_named_above_the_parent_is_refused() {
    let original = library(&[
        format!("Clean the house uuid:{OWN} sub:{PASSED}"),
        format!("Vacuum sub:{OWN}"),
    ]);
    let mut lib = original.clone();
    assert_eq!(
        lib.add_sub_item(1, item("Empty the bag"), Some(PASSED)),
        Err(AddSubItemError::LinkCycle)
    );
    assert_eq!(lib, original);
    assert_eq!(lib.link_cycles(), Vec::<Vec<usize>>::new());
    lib.add_sub_item(1, item("Empty the bag"), None).unwrap();
    assert_eq!(lib.link_cycles(), Vec::<Vec<usize>>::new());
}

#[test]
fn a_parent_with_its_own_uuid_takes_a_sub_item_whatever_is_named_above_it() {
    let mut lib = library(&[
        format!("Clean the house uuid:{OTHER} sub:{PASSED}"),
        format!("Vacuum uuid:{OWN} sub:{OTHER}"),
    ]);
    assert_eq!(
        lib.add_sub_item(1, item("Empty the bag"), Some(PASSED)),
        Ok(OWN)
    );
    assert_eq!(lib.link_cycles(), Vec::<Vec<usize>>::new());
}

#[test]
fn a_uuid_named_only_by_an_unrelated_item_is_accepted() {
    let mut lib = library(&["Clean the house".to_string(), format!("Wash sub:{PASSED}")]);
    assert_eq!(lib.add_sub_item(0, item("Milk"), Some(PASSED)), Ok(PASSED));
    assert_eq!(lib.link_cycles(), Vec::<Vec<usize>>::new());
}
