use super::*;
use rstest::rstest;

const A: &str = "uuid:00000000-0000-0000-0000-00000000000a";
const B: &str = "uuid:00000000-0000-0000-0000-00000000000b";
const UNDER_A: &str = "sub:00000000-0000-0000-0000-00000000000a";
const UNDER_B: &str = "sub:00000000-0000-0000-0000-00000000000b";
const DONE: &str = "x 2026-10-20 2026-10-19";

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, 28).unwrap()
}

fn library(lines: &[String]) -> TodoLibrary {
    let mut library = TodoLibrary::new(String::new());
    library.items = lines.iter().map(|line| line.parse().unwrap()).collect();
    library
}

fn config(completed: bool, future: bool, no_date: bool, reverse: bool) -> AppConfig {
    AppConfig {
        file_name: None,
        show_completed_items: completed,
        show_future_items: future,
        hide_no_date: no_date,
        reverse_sort: reverse,
        ..AppConfig::default()
    }
}

/// The rows as (file index, depth).
fn shown(rows: Vec<TreeRow>) -> Vec<(usize, usize)> {
    rows.iter().map(|row| (row.index, row.depth)).collect()
}

fn project(name: &str) -> TodoProject {
    TodoProject {
        name: name.to_owned(),
    }
}

fn context(name: &str) -> TodoContext {
    TodoContext {
        name: name.to_owned(),
    }
}

/// Three levels, an unrelated item, a sub-item written before its parent, siblings with different
/// due dates and a completed sub-item.
fn tree() -> TodoLibrary {
    library(&[
        format!("Late root due:2026-10-20 {A}"),             // 0
        format!("Grandchild {UNDER_B}"),                     // 1, before its parent
        "Unrelated due:2026-10-15".to_owned(),               // 2
        format!("Early child due:2026-10-02 {B} {UNDER_A}"), // 3
        format!("Late child due:2026-10-09 {UNDER_A}"),      // 4
        "Undated top".to_owned(),                            // 5
        format!("{DONE} Done leaf {UNDER_A}"),               // 6
    ])
}

#[test]
fn the_tree_follows_the_sort_order_among_siblings() {
    let library = tree();
    let at = |config| rows(&library, &config, today(), &[], &[]);
    assert_eq!(
        shown(at(config(false, false, false, false))),
        [(5, 0), (2, 0), (0, 0), (3, 1), (1, 2), (4, 1)]
    );
    assert_eq!(
        shown(at(config(false, false, false, true))),
        [(5, 0), (0, 0), (4, 1), (3, 1), (1, 2), (2, 0)]
    );
}

#[test]
fn completed_items_shown_take_their_place_in_the_tree() {
    let library = tree();
    assert_eq!(
        shown(rows(
            &library,
            &config(true, false, false, false),
            today(),
            &[],
            &[]
        )),
        [(5, 0), (2, 0), (0, 0), (6, 1), (3, 1), (1, 2), (4, 1)]
    );
}

#[test]
fn an_item_whose_parent_is_hidden_hangs_under_the_nearest_shown_parent() {
    let at = |lines: &[String], config| rows(&library(lines), &config, today(), &[], &[]);
    let hidden_done = [
        format!("Root {A}"),
        format!("{DONE} Middle {B} {UNDER_A}"),
        format!("Leaf {UNDER_B}"),
    ];
    assert_eq!(
        shown(at(&hidden_done, config(false, false, false, false))),
        [(0, 0), (2, 1)]
    );

    let future_root = [
        format!("Future root due:2026-11-15 {A}"),
        format!("Child {B} {UNDER_A}"),
        format!("Grandchild {UNDER_B}"),
    ];
    assert_eq!(
        shown(at(&future_root, config(false, false, false, false))),
        [(1, 0), (2, 1)]
    );

    let undated_parent = [
        format!("Parent {A}"),
        format!("Child due:2026-10-10 {B} {UNDER_A}"),
        format!("Grandchild due:2026-10-11 {UNDER_B}"),
    ];
    assert_eq!(
        shown(at(&undated_parent, config(false, false, true, false))),
        [(1, 0), (2, 1)]
    );
}

#[test]
fn a_tag_selection_lists_the_tree_of_the_tagged_parent() {
    let library = library(&[
        format!("Trip +travel {A}"),
        format!("Hotel {B} {UNDER_A}"),
        format!("Breakfast @phone {UNDER_B}"),
        "Plants @phone".to_owned(),
    ]);
    let config = config(false, false, false, false);
    assert_eq!(
        shown(rows(&library, &config, today(), &[project("travel")], &[])),
        [(0, 0), (1, 1), (2, 2)]
    );
    assert_eq!(
        shown(rows(&library, &config, today(), &[], &[context("phone")])),
        [(2, 0), (3, 0)]
    );
}

#[rstest]
#[case::forward(false)]
#[case::reversed(true)]
fn a_list_without_links_is_the_visible_list_at_depth_zero(#[case] reverse: bool) {
    let library = library(&[
        "Undated".to_owned(),
        "Late due:2026-10-20".to_owned(),
        "(A) Early due:2026-10-02".to_owned(),
        "(B) Undated with priority".to_owned(),
    ]);
    let config = config(true, true, false, reverse);
    let expected: Vec<_> = visible(&library.items, &config, today())
        .into_iter()
        .map(|index| (index, 0))
        .collect();
    assert_eq!(shown(rows(&library, &config, today(), &[], &[])), expected);
}

#[test]
fn the_indentation_is_a_checkbox_column_per_level_up_to_half_the_width() {
    assert_eq!(indent(0, 400.0), 0.0);
    assert_eq!(indent(1, 400.0), 24.0);
    assert_eq!(indent(3, 400.0), 72.0);
    assert_eq!(indent(100, 400.0), 200.0);
    assert_eq!(indent(2, 30.0), 15.0);
}
