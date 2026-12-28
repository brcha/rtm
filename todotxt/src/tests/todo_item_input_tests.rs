use super::*;
use crate::fixtures::{BOTH_TAGS, SUB_TAG, UUID_TAG, each_link_tag};
use rstest::rstest;
use rstest_reuse::apply;

#[test]
fn test_check_one_line_accepts_a_single_line() {
    assert_eq!(
        TodoItem::check_one_line("(A) Buy milk +home due:2026-01-01"),
        Ok(())
    );
    assert_eq!(TodoItem::check_one_line(""), Ok(()));
}

#[rstest]
#[case::line_feed("Buy milk\nx 2026-01-01 Pay rent")]
#[case::carriage_return("Buy milk\rPay rent")]
#[case::carriage_return_and_line_feed("Buy milk\r\nPay rent")]
#[case::trailing_line_feed("Buy milk\n")]
#[case::trailing_carriage_return("Buy milk\r")]
fn test_check_one_line_refuses_line_breaks(#[case] text: &str) {
    assert_eq!(
        TodoItem::check_one_line(text),
        Err(TodoItemLineError),
        "{text:?}"
    );
}

fn item(line: &str) -> TodoItem {
    line.parse().unwrap()
}

#[test]
fn check_links_accepts_a_line_without_link_tags() {
    let typed = item("(A) Buy milk +home");
    let current = item(&format!("Buy milk {UUID_TAG} {SUB_TAG}"));
    assert_eq!(typed.check_links(None), Ok(()));
    assert_eq!(typed.check_links(Some(&current)), Ok(()));
}

#[apply(each_link_tag)]
fn check_links_refuses_typed_tags_without_a_current_item(tags: &str) {
    let typed = item(&format!("Buy milk {tags}"));
    assert_eq!(typed.check_links(None), Err(TodoItemLinkError), "{tags}");
}

#[apply(each_link_tag)]
fn check_links_accepts_the_current_items_tags(tags: &str) {
    let current = item(&format!("Buy milk {UUID_TAG} {SUB_TAG}"));
    let typed = item(&format!("Buy bread {tags}"));
    assert_eq!(typed.check_links(Some(&current)), Ok(()), "{tags}");
}

#[rstest]
#[case::uuid("uuid:00000000-0000-0000-0000-000000000009")]
#[case::sub("sub:00000000-0000-0000-0000-000000000009")]
fn check_links_refuses_tags_other_than_the_current_items(#[case] tags: &str) {
    let current = item(&format!("Buy milk {UUID_TAG} {SUB_TAG}"));
    let typed = item(&format!("Buy milk {tags}"));
    assert_eq!(
        typed.check_links(Some(&current)),
        Err(TodoItemLinkError),
        "{tags}"
    );
}

#[rstest]
#[case::uuid(UUID_TAG)]
#[case::sub(SUB_TAG)]
fn check_links_refuses_tags_on_an_unlinked_item(#[case] tags: &str) {
    let unlinked = item("Buy milk");
    let typed = item(&format!("Buy milk {tags}"));
    assert_eq!(
        typed.check_links(Some(&unlinked)),
        Err(TodoItemLinkError),
        "{tags}"
    );
}

#[test]
fn without_links_leaves_the_rest_of_the_line() {
    let linked = item(&format!(
        "(A) 2026-01-05  Buy milk {UUID_TAG} +home due:2026-01-10 {SUB_TAG} h:1"
    ));
    assert_eq!(
        linked.without_links().to_string(),
        "(A) 2026-01-05  Buy milk +home due:2026-01-10 h:1"
    );
}
