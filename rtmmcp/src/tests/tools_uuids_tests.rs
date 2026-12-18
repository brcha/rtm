use super::support_tests::*;
use super::*;

const CLEAN: &str = "2026-01-01 Clean the house +home uuid:00000000-0000-0000-0000-000000000001";
const VACUUM: &str = "2026-01-01 Vacuum sub:00000000-0000-0000-0000-000000000001";
const DUST: &str = "x 2026-01-05 2026-01-01 Dust";
const COPIED: &str = "2026-01-01 Copied line uuid:00000000-0000-0000-0000-000000000001";

/// Items 1 and 4 share a uuid; item 3 is done, so `archive_items` would move it.
fn repeated() -> Source {
    source_with(&format!("{CLEAN}\n{VACUUM}\n{DUST}\n{COPIED}\n"))
}

fn message() -> String {
    format!(
        "Items 1 and 4 share a uuid, so their sub-items cannot be told apart:\n\
         1 {CLEAN}\n4 {COPIED}\n\
         No change is possible until the user has fixed this. Ask them to run 'rtmcli fix-uuids' \
         on this\nfile, or to use Fix uuids in rtmapp."
    )
}

#[test]
fn test_every_change_is_refused_for_a_repeated_uuid() {
    let source = repeated();
    let refusal = Err(format!("{} Nothing was changed.", message()));
    assert_eq!(add_item(&source, "Buy milk"), refusal);
    assert_eq!(add_sub_item(&source, 2, VACUUM, "Buy milk"), refusal);
    assert_eq!(complete_item(&source, 2, VACUUM), refusal);
    assert_eq!(uncomplete_item(&source, 3, DUST), refusal);
    assert_eq!(edit_item(&source, 2, VACUUM, "Vacuum the car"), refusal);
    assert_eq!(delete_item(&source, 2, VACUUM), refusal);
    assert_eq!(move_item(&source, 2, VACUUM, Some((1, CLEAN))), refusal);
    assert_eq!(archive_items(&source, None), refusal);
    assert_eq!(lines(&source), [CLEAN, VACUUM, DUST, COPIED]);
    assert!(!source.path.with_file_name("done.txt").exists());
    remove(source);
}

#[test]
fn test_listing_shows_the_repeated_uuid_below_the_result() {
    let source = repeated();
    let message = message();
    assert_eq!(
        list_items(&source, &Filter::default()).unwrap(),
        format!("1 {CLEAN}\n2 {VACUUM}\n4 {COPIED}\n\n{message}")
    );
    let nothing = Filter {
        text: Some("nowhere".to_owned()),
        ..Filter::default()
    };
    assert_eq!(
        list_items(&source, &nothing).unwrap(),
        format!("No matching items.\n\n{message}")
    );
    assert_eq!(
        list_projects_and_contexts(&source).unwrap(),
        format!("+home (2 open)\n\n{message}")
    );
    remove(source);
}

#[test]
fn test_the_message_names_every_group_and_item() {
    let [a, b] = [
        "uuid:00000000-0000-0000-0000-00000000000a",
        "uuid:00000000-0000-0000-0000-00000000000b",
    ];
    let source = source_with(&format!("A {a}\nB {b}\nC {a}\nD {b}\nE {a}\n"));
    let listed = list_items(&source, &Filter::default()).unwrap();
    let fix = "No change is possible until the user has fixed this. Ask them to run \
               'rtmcli fix-uuids' on this\nfile, or to use Fix uuids in rtmapp.";
    let expected = format!(
        "\n\nItems 1, 3 and 5 share a uuid, so their sub-items cannot be told apart:\n\
         1 A {a}\n3 C {a}\n5 E {a}\n{fix}\n\
         Items 2 and 4 share a uuid, so their sub-items cannot be told apart:\n\
         2 B {b}\n4 D {b}\n{fix}"
    );
    assert!(listed.ends_with(&expected), "{listed}");
    remove(source);
}
