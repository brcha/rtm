use super::support_tests::*;
use super::*;

const LOST: &str = "2026-01-01 Lost +home uuid:00000000-0000-0000-0000-000000000002 \
    sub:00000000-0000-0000-0000-00000000000f";
const DUST: &str = "x 2026-01-05 2026-01-01 Dust";
const BELOW: &str = "Below the lost one sub:00000000-0000-0000-0000-000000000002";

const FIX: &str = "No change is possible until the user has fixed this. Ask them to run \
    'rtmcli fix-parents' on this\nfile, or to use Fix parents in rtmapp.";

/// Item 1 has a missing parent, item 2 is done so `archive_items` would move it, and item 3 is
/// linked under item 1.
fn missing() -> Source {
    source_with(&format!("{LOST}\n{DUST}\n{BELOW}\n"))
}

fn message() -> String {
    format!("sub: names a parent that is not in the file, on:\n1 {LOST}\n{FIX}")
}

#[test]
fn test_every_change_is_refused_for_a_missing_parent() {
    let source = missing();
    let refusal = Err(format!("{} Nothing was changed.", message()));
    assert_eq!(add_item(&source, "Buy milk"), refusal);
    assert_eq!(add_sub_item(&source, 3, BELOW, "Buy milk"), refusal);
    assert_eq!(complete_item(&source, 1, LOST), refusal);
    assert_eq!(uncomplete_item(&source, 2, DUST), refusal);
    assert_eq!(edit_item(&source, 1, LOST, "Lost again"), refusal);
    assert_eq!(delete_item(&source, 1, LOST), refusal);
    assert_eq!(move_item(&source, 3, BELOW, Some((1, LOST))), refusal);
    assert_eq!(archive_items(&source, None), refusal);
    assert_eq!(lines(&source), [LOST, DUST, BELOW]);
    assert!(!source.path.with_file_name("done.txt").exists());
    remove(source);
}

#[test]
fn test_listing_shows_the_missing_parent_below_the_result() {
    let source = missing();
    let message = message();
    assert_eq!(
        list_items(&source, &Filter::default()).unwrap(),
        format!("1 {LOST}\n3 {BELOW}\n\n{message}")
    );
    assert_eq!(
        list_projects_and_contexts(&source).unwrap(),
        format!("+home (2 open)\n\n{message}")
    );
    remove(source);
}

#[test]
fn test_the_message_has_one_block_for_every_missing_parent() {
    let other = "Other sub:00000000-0000-0000-0000-00000000000e";
    let source = source_with(&format!("{LOST}\nPlain\n{other}\n"));
    let expected =
        format!("sub: names a parent that is not in the file, on:\n1 {LOST}\n3 {other}\n{FIX}");
    let listed = list_items(&source, &Filter::default()).unwrap();
    assert!(listed.ends_with(&format!("\n\n{expected}")), "{listed}");
    remove(source);
}

#[test]
fn test_a_missing_parent_is_reported_after_the_other_two_problems() {
    let paint = "Paint uuid:00000000-0000-0000-0000-000000000001 \
                 sub:00000000-0000-0000-0000-000000000003";
    let sand = "Sand uuid:00000000-0000-0000-0000-000000000003 \
                sub:00000000-0000-0000-0000-000000000001";
    let [clean, copied] = [
        "Clean the house uuid:00000000-0000-0000-0000-000000000004",
        "Copied line uuid:00000000-0000-0000-0000-000000000004",
    ];
    let cycle = source_with(&format!("{LOST}\n{paint}\n{sand}\n"));
    let listed = list_items(&cycle, &Filter::default()).unwrap();
    let appended = listed.rsplit("\n\n").next().unwrap();
    assert!(
        appended.starts_with("A sub: link cycle runs through:"),
        "{appended}"
    );
    assert!(!appended.contains("not in the file"), "{appended}");
    assert_eq!(
        add_item(&cycle, "Buy milk").unwrap_err(),
        format!("{appended} Nothing was changed.")
    );
    remove(cycle);

    let all = source_with(&format!("{LOST}\n{paint}\n{sand}\n{clean}\n{copied}\n"));
    let listed = list_items(&all, &Filter::default()).unwrap();
    let appended = listed.rsplit("\n\n").next().unwrap();
    assert!(
        appended.starts_with("Items 4 and 5 share a uuid"),
        "{appended}"
    );
    assert!(!appended.contains("link cycle"), "{appended}");
    assert!(!appended.contains("not in the file"), "{appended}");
    assert_eq!(
        add_item(&all, "Buy milk").unwrap_err(),
        format!("{appended} Nothing was changed.")
    );
    remove(all);
}
