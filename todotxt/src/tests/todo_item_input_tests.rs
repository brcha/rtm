use super::*;

#[test]
fn test_check_one_line_accepts_a_single_line() {
    assert_eq!(
        TodoItem::check_one_line("(A) Buy milk +home due:2026-01-01"),
        Ok(())
    );
    assert_eq!(TodoItem::check_one_line(""), Ok(()));
}

#[test]
fn test_check_one_line_refuses_line_breaks() {
    for text in [
        "Buy milk\nx 2026-01-01 Pay rent",
        "Buy milk\rPay rent",
        "Buy milk\r\nPay rent",
        "Buy milk\n",
        "Buy milk\r",
    ] {
        assert_eq!(
            TodoItem::check_one_line(text),
            Err(TodoItemLineError),
            "{text:?}"
        );
    }
}

const UUID_TAG: &str = "uuid:00000000-0000-0000-0000-000000000001";
const SUB_TAG: &str = "sub:00000000-0000-0000-0000-000000000002";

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

#[test]
fn check_links_refuses_typed_tags_without_a_current_item() {
    for tags in [UUID_TAG, SUB_TAG, &format!("{UUID_TAG} {SUB_TAG}")] {
        let typed = item(&format!("Buy milk {tags}"));
        assert_eq!(typed.check_links(None), Err(TodoItemLinkError), "{tags}");
    }
}

#[test]
fn check_links_accepts_only_the_current_items_tags() {
    let current = item(&format!("Buy milk {UUID_TAG} {SUB_TAG}"));
    for tags in [UUID_TAG, SUB_TAG, &format!("{UUID_TAG} {SUB_TAG}")] {
        let typed = item(&format!("Buy bread {tags}"));
        assert_eq!(typed.check_links(Some(&current)), Ok(()), "{tags}");
    }
    for tags in [
        "uuid:00000000-0000-0000-0000-000000000009",
        "sub:00000000-0000-0000-0000-000000000009",
    ] {
        let typed = item(&format!("Buy milk {tags}"));
        assert_eq!(
            typed.check_links(Some(&current)),
            Err(TodoItemLinkError),
            "{tags}"
        );
    }
    let unlinked = item("Buy milk");
    for tags in [UUID_TAG, SUB_TAG] {
        let typed = item(&format!("Buy milk {tags}"));
        assert_eq!(
            typed.check_links(Some(&unlinked)),
            Err(TodoItemLinkError),
            "{tags}"
        );
    }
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
