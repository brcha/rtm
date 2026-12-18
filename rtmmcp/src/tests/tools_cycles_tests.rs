use super::support_tests::*;
use super::*;

const PAINT: &str = "2026-01-01 Paint +home uuid:00000000-0000-0000-0000-000000000001 \
    sub:00000000-0000-0000-0000-000000000002";
const DUST: &str = "x 2026-01-05 2026-01-01 Dust";
const SAND: &str = "2026-01-01 Sand uuid:00000000-0000-0000-0000-000000000002 \
    sub:00000000-0000-0000-0000-000000000001";

const FIX: &str = "No change is possible until the user has fixed this. Ask them to run \
    'rtmcli fix-cycles' on this\nfile, or to use Fix cycles in rtmapp.";

/// Items 1 and 3 are a link cycle; item 2 is done, so `archive_items` would move it.
fn cycle() -> Source {
    source_with(&format!("{PAINT}\n{DUST}\n{SAND}\n"))
}

fn message() -> String {
    format!("A sub: link cycle runs through:\n1 {PAINT}\n3 {SAND}\n{FIX}")
}

#[test]
fn test_every_change_is_refused_for_a_link_cycle() {
    let source = cycle();
    let refusal = Err(format!("{} Nothing was changed.", message()));
    assert_eq!(add_item(&source, "Buy milk"), refusal);
    assert_eq!(add_sub_item(&source, 3, SAND, "Buy milk"), refusal);
    assert_eq!(complete_item(&source, 3, SAND), refusal);
    assert_eq!(uncomplete_item(&source, 2, DUST), refusal);
    assert_eq!(edit_item(&source, 3, SAND, "Sand the door"), refusal);
    assert_eq!(delete_item(&source, 3, SAND), refusal);
    assert_eq!(move_item(&source, 3, SAND, Some((1, PAINT))), refusal);
    assert_eq!(archive_items(&source, None), refusal);
    assert_eq!(lines(&source), [PAINT, DUST, SAND]);
    assert!(!source.path.with_file_name("done.txt").exists());
    remove(source);
}

#[test]
fn test_listing_shows_the_link_cycle_below_the_result() {
    let source = cycle();
    let message = message();
    assert_eq!(
        list_items(&source, &Filter::default()).unwrap(),
        format!("1 {PAINT}\n3 {SAND}\n\n{message}")
    );
    assert_eq!(
        list_projects_and_contexts(&source).unwrap(),
        format!("+home (1 open)\n\n{message}")
    );
    remove(source);
}

#[test]
fn test_the_message_has_a_block_for_every_cycle() {
    let own = "Own uuid:00000000-0000-0000-0000-00000000000a \
               sub:00000000-0000-0000-0000-00000000000a";
    let source = source_with(&format!("{own}\n{PAINT}\n{SAND}\n"));
    let listed = list_items(&source, &Filter::default()).unwrap();
    let expected = format!(
        "\n\nA sub: link cycle runs through:\n1 {own}\n{FIX}\n\
         A sub: link cycle runs through:\n2 {PAINT}\n3 {SAND}\n{FIX}"
    );
    assert!(listed.ends_with(&expected), "{listed}");
    remove(source);
}

#[test]
fn test_a_repeated_uuid_is_reported_before_a_link_cycle() {
    let [clean, copied] = [
        "Clean the house uuid:00000000-0000-0000-0000-000000000003",
        "Copied line uuid:00000000-0000-0000-0000-000000000003",
    ];
    let source = source_with(&format!("{PAINT}\n{SAND}\n{clean}\n{copied}\n"));
    let message = format!(
        "Items 3 and 4 share a uuid, so their sub-items cannot be told apart:\n\
         3 {clean}\n4 {copied}\n\
         No change is possible until the user has fixed this. Ask them to run 'rtmcli fix-uuids' \
         on this\nfile, or to use Fix uuids in rtmapp."
    );
    assert_eq!(
        add_item(&source, "Buy milk"),
        Err(format!("{message} Nothing was changed."))
    );
    assert_eq!(
        list_items(&source, &Filter::default()).unwrap(),
        format!("1 {PAINT}\n2 {SAND}\n3 {clean}\n4 {copied}\n\n{message}")
    );
    remove(source);
}
