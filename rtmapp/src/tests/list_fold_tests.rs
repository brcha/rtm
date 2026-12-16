use super::*;

const A: &str = "uuid:00000000-0000-0000-0000-00000000000a";
const B: &str = "uuid:00000000-0000-0000-0000-00000000000b";
const UNDER_A: &str = "sub:00000000-0000-0000-0000-00000000000a";
const UNDER_B: &str = "sub:00000000-0000-0000-0000-00000000000b";
const DONE: &str = "x 2026-10-20 2026-10-19";

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, 28).unwrap()
}

fn uuid(tag: &str) -> Uuid {
    Uuid::parse_str(tag.split_once(':').unwrap().1).unwrap()
}

fn library(lines: &[String]) -> TodoLibrary {
    let mut library = TodoLibrary::new(String::new());
    library.items = lines.iter().map(|line| line.parse().unwrap()).collect();
    library
}

fn config(completed: bool) -> AppConfig {
    AppConfig {
        file_name: None,
        show_completed_items: completed,
        ..AppConfig::default()
    }
}

/// Root, its child and grandchild, a second child and an unrelated item, in file order.
fn tree() -> Vec<String> {
    vec![
        format!("Root {A}"),
        format!("Child {B} {UNDER_A}"),
        format!("Grandchild {UNDER_B}"),
        format!("Sibling {UNDER_A}"),
        "Unrelated".to_owned(),
    ]
}

/// The folded rows as (file index, depth, sub-items), for the items in `collapsed` collapsed.
fn folded(
    lines: &[String],
    config: &AppConfig,
    collapsed: &[&str],
    projects: &[TodoProject],
    contexts: &[TodoContext],
) -> Vec<(usize, usize, SubItems)> {
    let library = library(lines);
    let rows = rows(&library, config, today(), projects, contexts);
    let collapsed = collapsed.iter().map(|tag| uuid(tag)).collect();
    fold(&library.items, &rows, &collapsed)
        .into_iter()
        .map(|row| (row.index, row.depth, row.sub_items))
        .collect()
}

#[test]
fn nothing_collapsed_shows_every_row_with_an_arrow_on_the_parents() {
    assert_eq!(
        folded(&tree(), &config(false), &[], &[], &[]),
        [
            (0, 0, SubItems::Shown),
            (1, 1, SubItems::Shown),
            (2, 2, SubItems::None),
            (3, 1, SubItems::None),
            (4, 0, SubItems::None),
        ]
    );
}

#[test]
fn a_collapsed_item_hides_its_sub_items() {
    assert_eq!(
        folded(&tree(), &config(false), &[B], &[], &[]),
        [
            (0, 0, SubItems::Shown),
            (1, 1, SubItems::Hidden(1)),
            (3, 1, SubItems::None),
            (4, 0, SubItems::None),
        ]
    );
}

#[test]
fn a_collapsed_root_counts_the_rows_of_every_level() {
    let top = [(0, 0, SubItems::Hidden(3)), (4, 0, SubItems::None)];
    assert_eq!(folded(&tree(), &config(false), &[A], &[], &[]), top);
    assert_eq!(folded(&tree(), &config(false), &[A, B], &[], &[]), top);
}

#[test]
fn a_collapsed_item_that_a_view_setting_hides_hides_nothing() {
    let lines = [
        format!("Root {A}"),
        format!("{DONE} Middle {B} {UNDER_A}"),
        format!("Leaf {UNDER_B}"),
    ];
    let hide_done = config(false);
    assert_eq!(
        folded(&lines, &hide_done, &[B], &[], &[]),
        [(0, 0, SubItems::Shown), (2, 1, SubItems::None)]
    );
    assert_eq!(
        folded(&lines, &hide_done, &[A, B], &[], &[]),
        [(0, 0, SubItems::Hidden(1))]
    );
}

#[test]
fn an_item_whose_sub_items_are_all_hidden_by_a_view_setting_has_none() {
    let lines = [format!("Root {A}"), format!("{DONE} Leaf {UNDER_A}")];
    assert_eq!(
        folded(&lines, &config(false), &[A], &[], &[]),
        [(0, 0, SubItems::None)]
    );
    assert_eq!(
        folded(&lines, &config(true), &[A], &[], &[]),
        [(0, 0, SubItems::Hidden(1))]
    );
}

#[test]
fn a_tag_selection_leaves_a_collapsed_parent_collapsed() {
    let lines = [
        format!("Trip +travel {A}"),
        format!("Hotel {B} {UNDER_A}"),
        format!("Breakfast @phone {UNDER_B}"),
    ];
    let travel = [TodoProject {
        name: "travel".to_owned(),
    }];
    let phone = [TodoContext {
        name: "phone".to_owned(),
    }];
    assert_eq!(
        folded(&lines, &config(false), &[A], &travel, &[]),
        [(0, 0, SubItems::Hidden(2))]
    );
    // The sub-item matches by its own tag; its parents are not in the list to hide it.
    assert_eq!(
        folded(&lines, &config(false), &[A, B], &[], &phone),
        [(2, 0, SubItems::None)]
    );
}

#[test]
fn an_empty_list_has_no_rows() {
    assert_eq!(folded(&[], &config(false), &[A], &[], &[]), []);
}
