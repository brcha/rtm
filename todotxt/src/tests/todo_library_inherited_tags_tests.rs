use super::support_tests::{context, library, project};
use super::*;

const A: Uuid = Uuid::from_u128(1);
const B: Uuid = Uuid::from_u128(2);
const MISSING: Uuid = Uuid::from_u128(3);

fn parent_and_sub_item() -> TodoLibrary {
    library(&[
        format!("Parent +work @office uuid:{A}"),
        format!("Child sub:{A}"),
    ])
}

#[test]
fn a_sub_item_is_listed_under_its_parents_project_and_context() {
    let lib = parent_and_sub_item();
    assert_eq!(lib.filter_items(&[project("work")], &[]), [0, 1]);
    assert_eq!(lib.filter_items(&[], &[context("office")]), [0, 1]);
}

#[test]
fn tags_reach_down_every_level() {
    let lib = library(&[
        format!("Top +work uuid:{A}"),
        format!("Middle uuid:{B} sub:{A}"),
        format!("Bottom sub:{B}"),
    ]);
    assert_eq!(lib.filter_items(&[project("WORK")], &[]), [0, 1, 2]);
}

#[test]
fn a_sub_item_written_before_its_parent_is_listed() {
    let lib = library(&[format!("Child sub:{A}"), format!("Parent +work uuid:{A}")]);
    assert_eq!(lib.filter_items(&[project("work")], &[]), [0, 1]);
}

#[test]
fn wanted_tags_may_come_from_different_levels() {
    let lib = library(&[
        format!("Parent +work uuid:{A}"),
        format!("Child @phone sub:{A}"),
    ]);
    assert_eq!(
        lib.filter_items(&[project("work")], &[context("phone")]),
        [1]
    );
}

#[test]
fn a_parent_does_not_carry_its_sub_items_tags() {
    let lib = library(&[
        format!("Parent uuid:{A}"),
        format!("Child +work @phone sub:{A}"),
    ]);
    assert_eq!(lib.filter_items(&[project("work")], &[]), [1]);
    assert_eq!(lib.filter_items(&[], &[context("phone")]), [1]);
}

#[test]
fn a_missing_parent_passes_nothing_down() {
    let lib = library(&[
        format!("Orphan +own sub:{MISSING}"),
        "Other +work".to_string(),
    ]);
    assert_eq!(lib.filter_items(&[project("own")], &[]), [0]);
    assert_eq!(lib.filter_items(&[project("work")], &[]), [1]);
}

#[test]
fn a_cycle_member_has_only_its_own_tags_and_passes_them_down() {
    let lib = library(&[
        format!("First +first uuid:{A} sub:{B}"),
        format!("Second +second uuid:{B} sub:{A}"),
        format!("Below sub:{A}"),
    ]);
    assert_eq!(lib.filter_items(&[project("first")], &[]), [0, 2]);
    assert_eq!(lib.filter_items(&[project("second")], &[]), [1]);
    assert_eq!(
        lib.projects(),
        [(project("first"), 2), (project("second"), 1)]
    );
}

#[test]
fn only_the_first_of_two_items_with_one_uuid_passes_tags_down() {
    let lib = library(&[
        format!("First +first uuid:{A}"),
        format!("Second +second uuid:{A}"),
        format!("Child sub:{A}"),
    ]);
    assert_eq!(lib.filter_items(&[project("first")], &[]), [0, 2]);
    assert_eq!(lib.filter_items(&[project("second")], &[]), [1]);
}

#[test]
fn a_done_parent_passes_its_tags_on() {
    let lib = library(&[format!("x Parent +work uuid:{A}"), format!("Child sub:{A}")]);
    assert_eq!(lib.filter_items(&[project("work")], &[]), [0, 1]);
    assert_eq!(lib.projects(), [(project("work"), 1)]);
}

#[test]
fn a_done_sub_item_is_listed_and_not_counted() {
    let lib = library(&[
        format!("Parent +work @office uuid:{A}"),
        format!("x Child sub:{A}"),
    ]);
    assert_eq!(lib.filter_items(&[project("work")], &[]), [0, 1]);
    assert_eq!(lib.projects(), [(project("work"), 1)]);
    assert_eq!(lib.contexts(), [(context("office"), 1)]);
}

#[test]
fn an_open_sub_item_is_counted_under_its_parents_tags() {
    let lib = parent_and_sub_item();
    assert_eq!(lib.projects(), [(project("work"), 2)]);
    assert_eq!(lib.contexts(), [(context("office"), 2)]);
}

#[test]
fn a_tag_on_an_item_and_its_parent_counts_once() {
    let lib = library(&[
        format!("Parent +work @a uuid:{A}"),
        format!("Child +Work @A sub:{A}"),
    ]);
    assert_eq!(lib.projects(), [(project("work"), 2)]);
    assert_eq!(lib.contexts(), [(context("a"), 2)]);
}

#[test]
fn a_tag_is_spelled_as_first_written_not_as_first_inherited() {
    let lib = library(&[
        format!("Child sub:{A}"),
        "Other +work".to_string(),
        format!("Parent +Work uuid:{A}"),
    ]);
    assert_eq!(lib.projects(), [(project("work"), 3)]);
}

#[test]
fn every_count_equals_the_open_items_its_filter_lists() {
    let lib = library(&[
        format!("x Root +work @home uuid:{A}"),
        format!("Middle +Side uuid:{B} sub:{A}"),
        format!("x Leaf @phone sub:{B}"),
        format!("Other leaf +work @Phone sub:{B}"),
        "Unrelated +side @home".to_string(),
    ]);
    assert_eq!(lib.projects(), [(project("Side"), 3), (project("work"), 2)]);
    assert_eq!(
        lib.contexts(),
        [(context("home"), 3), (context("phone"), 1)]
    );
    let open = |indices: Vec<usize>| indices.into_iter().filter(|&i| !lib.items[i].done).count();
    for (tag, count) in lib.projects() {
        let listed = lib.filter_items(std::slice::from_ref(&tag), &[]);
        assert_eq!(open(listed), count, "+{}", tag.name);
    }
    for (tag, count) in lib.contexts() {
        let listed = lib.filter_items(&[], std::slice::from_ref(&tag));
        assert_eq!(open(listed), count, "@{}", tag.name);
    }
}
