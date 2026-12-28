use super::support_tests::*;
use super::*;
use rstest::rstest;

const A: &str = "uuid:00000000-0000-0000-0000-00000000000a";
const B: &str = "uuid:00000000-0000-0000-0000-00000000000b";
const MILK: &str = "2026-11-01 Buy milk";
const FLAT: &str = "2026-11-03 Clean the flat";
const VACUUM: &str = "2026-11-04 Vacuum the hall";
const RENT: &str = "2026-11-05 Pay rent";
const DUST: &str = "x 2026-11-06 2026-11-01 Dust";
const SWEEP: &str = "x 2026-11-06 2026-11-01 Sweep";

/// Item 1 has no `uuid:`; item 2 has one and item 3 is its sub-item; item 4 has a `uuid:` of its
/// own; item 5 is done and item 6 is a done sub-item of item 2.
fn lines_of_flat() -> [String; 6] {
    [
        MILK.to_owned(),
        format!("{FLAT} {A}"),
        format!("{VACUUM} sub:{}", &A[5..]),
        format!("{RENT} {B}"),
        DUST.to_owned(),
        format!("{SWEEP} sub:{}", &A[5..]),
    ]
}

fn flat() -> (Source, [String; 6]) {
    let lines = lines_of_flat();
    (source_with(&format!("{}\n", lines.join("\n"))), lines)
}

fn bytes(source: &Source) -> String {
    std::fs::read_to_string(&source.path).unwrap()
}

#[test]
fn test_a_move_gives_a_parent_without_a_uuid_one_and_shows_both_lines() {
    let (source, before) = flat();
    let result = move_item(&source, 4, &before[3], Some((1, MILK))).unwrap();
    let saved = lines(&source);
    let uuid = uuid_of(&saved[0]);
    assert_eq!(saved[0], format!("{MILK} uuid:{uuid}"));
    assert_eq!(saved[3], format!("{RENT} {B} sub:{uuid}"));
    assert_eq!(saved[1..3], before[1..3]);
    assert_eq!(saved[4..], before[4..]);
    assert_eq!(
        result,
        format!("Moved 4 {}\nParent: 1 {}", saved[3], saved[0])
    );
    remove(source);
}

#[test]
fn test_a_move_keeps_the_line_of_a_parent_that_has_a_uuid() {
    let (source, before) = flat();
    let result = move_item(&source, 4, &before[3], Some((2, &before[1]))).unwrap();
    let saved = lines(&source);
    assert_eq!(saved[1], before[1]);
    assert_eq!(saved[3], format!("{RENT} {B} sub:{}", &A[5..]));
    assert_eq!(
        result,
        format!("Moved 4 {}\nParent: 2 {}", saved[3], before[1])
    );
    remove(source);
}

#[test]
fn test_a_move_to_the_top_level_takes_the_sub_tag_and_leaves_the_sub_items_alone() {
    let (a, b) = (&A[5..], &B[5..]);
    let tree = [
        format!("Top {A}"),
        format!("Middle {B} sub:{a}"),
        format!("Bottom sub:{b}"),
    ];
    let source = source_with(&format!("{}\n", tree.join("\n")));
    let result = move_item(&source, 2, &tree[1], None).unwrap();
    assert_eq!(
        lines(&source),
        [tree[0].as_str(), &format!("Middle {B}"), tree[2].as_str()]
    );
    assert_eq!(
        result,
        format!("Moved 2 Middle {B}\nIt is now a top-level item.")
    );
    remove(source);
}

#[test]
fn test_an_item_that_is_already_there_is_refused() {
    let (source, before) = flat();
    let start = bytes(&source);
    assert_eq!(
        move_item(&source, 3, &before[2], Some((2, &before[1]))).unwrap_err(),
        "Item 3 is already a sub-item of item 2. Nothing was changed."
    );
    assert_eq!(
        move_item(&source, 1, MILK, None).unwrap_err(),
        "Item 1 is already a top-level item. Nothing was changed."
    );
    assert_eq!(bytes(&source), start);
    remove(source);
}

const OWN_TREE: &str = "an item cannot be moved under itself or an item below it";
const DONE_PARENT: &str = "the parent of a done item cannot be changed";

/// An item and a parent are a number of `flat` and, when the call names a wrong line, that line.
#[rstest]
#[case::under_itself(
    (4, None),
    Some((4, None)),
    format!("Item 4 cannot be moved: {OWN_TREE}.")
)]
#[case::under_its_sub_item(
    (2, None),
    Some((3, None)),
    format!("Item 2 cannot be moved: {OWN_TREE}.")
)]
#[case::a_done_item_under_a_parent(
    (5, None),
    Some((1, None)),
    format!("Item 5 cannot be moved: {DONE_PARENT}.")
)]
#[case::a_done_item_to_the_top_level(
    (5, None),
    None,
    format!("Item 5 cannot be moved: {DONE_PARENT}.")
)]
#[case::a_done_item_already_there_is_refused_as_done(
    (6, None),
    Some((2, None)),
    format!("Item 6 cannot be moved: {DONE_PARENT}.")
)]
#[case::under_a_done_item(
    (4, None),
    Some((5, None)),
    "Item 5 cannot be the parent: a done item cannot get a sub-item.".to_owned()
)]
#[case::a_vanished_item(
    (4, Some("Sweep up")),
    Some((1, None)),
    "No item reads 'Sweep up' any more; list the items again.".to_owned()
)]
#[case::a_vanished_parent(
    (4, None),
    Some((1, Some("Sweep up"))),
    "No item reads 'Sweep up' any more; list the items again.".to_owned()
)]
fn test_refusals_change_nothing(
    #[case] item: (usize, Option<&str>),
    #[case] parent: Option<(usize, Option<&str>)>,
    #[case] expected: String,
) {
    let (source, before) = flat();
    let start = bytes(&source);
    let (number, wrong) = item;
    let line = wrong.unwrap_or(&before[number - 1]);
    let parent = parent.map(|(number, wrong)| (number, wrong.unwrap_or(&before[number - 1])));
    assert_eq!(
        move_item(&source, number, line, parent).unwrap_err(),
        format!("{expected} Nothing was changed.")
    );
    assert_eq!(bytes(&source), start);
    remove(source);
}

#[test]
fn test_a_second_move_under_a_parent_needs_the_parents_current_line() {
    let (source, before) = flat();
    move_item(&source, 4, &before[3], Some((1, MILK))).unwrap();
    let current = lines(&source)[0].clone();
    let start = bytes(&source);
    let error = move_item(&source, 3, &lines(&source)[2], Some((1, MILK))).unwrap_err();
    assert_eq!(
        error,
        format!(
            "No item reads '{MILK}' any more; list the items again. \
             It now reads: 1 {current} Nothing was changed."
        )
    );
    assert_eq!(bytes(&source), start);
    move_item(&source, 3, &lines(&source)[2], Some((1, &current))).unwrap();
    let saved = lines(&source);
    let uuid = uuid_of(&current);
    assert!(saved[2].ends_with(&format!("sub:{uuid}")), "{saved:?}");
    assert!(saved[3].ends_with(&format!("sub:{uuid}")), "{saved:?}");
    remove(source);
}

#[test]
fn test_the_moved_item_is_not_found_by_its_line_from_before_the_move() {
    let (source, before) = flat();
    move_item(&source, 4, &before[3], Some((1, MILK))).unwrap();
    move_item(&source, 3, &before[2], None).unwrap();
    let start = bytes(&source);
    // Item 4 has a uuid: the refusal shows its line. Item 3 has none: it must be listed again.
    let rent = lines(&source)[3].clone();
    let error = move_item(&source, 4, &before[3], None).unwrap_err();
    assert_eq!(
        error,
        format!(
            "No item reads '{}' any more; list the items again. It now reads: 4 {rent} \
             Nothing was changed.",
            before[3]
        )
    );
    let error = move_item(&source, 3, &before[2], None).unwrap_err();
    assert_eq!(
        error,
        format!(
            "No item reads '{}' any more; list the items again. Nothing was changed.",
            before[2]
        )
    );
    assert_eq!(bytes(&source), start);
    remove(source);
}

#[test]
fn test_a_move_does_not_create_a_missing_file() {
    let source = source_with("");
    std::fs::remove_file(&source.path).unwrap();
    assert!(move_item(&source, 1, MILK, None).is_err());
    assert!(!source.path.exists());
    remove(source);
}

#[test]
fn test_the_commit_subject_of_a_move_leaves_link_tags_and_the_place_out() {
    let (_, before) = flat();
    let source = synced_source_with(&format!("{}\n", before.join("\n")));
    let dir = source.path.parent().unwrap().to_owned();
    let subject = || git(&dir, &["log", "-1", "--format=%s"]);
    // A refusal commits nothing.
    assert!(move_item(&source, 3, &before[2], Some((2, &before[1]))).is_err());
    assert_eq!(subject(), "start");
    move_item(&source, 4, &before[3], Some((2, &before[1]))).unwrap();
    assert_eq!(subject(), format!("rtm: move {RENT}"));
    assert_eq!(git(&dir, &["status", "--porcelain", "todo.txt"]), "");
    remove(source);
}
