use chrono::{Duration, Local};
use rstest::rstest;
use rstest_reuse::{apply, template};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PARENT: &str = "aaaaaaaa-1234-1234-1234-123456789abc";
const TRIP: &str = "bbbbbbbb-1234-1234-1234-123456789abc";
const BOB: &str = "cccccccc-1234-1234-1234-123456789abc";

fn day(days: i64) -> String {
    (Local::now().date_naive() + Duration::days(days))
        .format("%Y-%m-%d")
        .to_string()
}

/// Open items under a project, a context and every date filter; a parent and a sub-item that
/// matches a filter its parent does not; a completed item with a tag.
fn fixture() -> Vec<String> {
    vec![
        format!("Parent task uuid:{PARENT}"),
        format!("Pay the rent +home due:{}", day(-1)),
        format!("Call Bob +work @phone due:{} uuid:{BOB}", day(0)),
        format!("Buy milk @phone due:{}", day(3)),
        format!("Write report +work due:{}", day(3)),
        format!("Plan the trip due:{} uuid:{TRIP}", day(10)),
        "Read a book".to_owned(),
        format!("Child task @phone due:{} sub:{PARENT}", day(2)),
        format!("x {} Archive the notes +work", day(0)),
    ]
}

fn todo_file(name: &str, lines: &[String]) -> PathBuf {
    // Its own directory per call: the cases of one test run side by side.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("rtmcli-filter-option-{pid}-{call}-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("todo.txt");
    fs::write(&file, lines.join("\n") + "\n").unwrap();
    file
}

fn cleanup(file: &Path) {
    fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

/// Runs rtmcli on `file` with `args`, with the environment that would change the outcome cleared.
fn rtmcli(file: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rtmcli"))
        .arg("-f")
        .arg(file)
        .args(args)
        .env_remove("TODOTXT")
        .env_remove("RTM_NO_SYNC")
        .env_remove("RTM_VCS")
        .env_remove("RTM_UPDATE_URL")
        .env_remove("RTM_ARCHIVE_DAYS")
        .output()
        .unwrap()
}

fn lines(file: &Path) -> Vec<String> {
    fs::read_to_string(file)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// The rows a successful `list` printed, as the text of their lines: the number and the tree
/// indent stripped. The row's place is its position plus one.
fn list(file: &Path, args: &[&str]) -> Vec<String> {
    let mut all = vec!["list"];
    all.extend_from_slice(args);
    let output = rtmcli(file, &all);
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .skip(1)
        .filter(|line| *line != "No items found.")
        .map(|line| {
            let (_, text) = line.split_once(". ").unwrap();
            text.trim_start().to_owned()
        })
        .collect()
}

/// The number `list` prints for the row that starts with `text`.
fn number(rows: &[String], text: &str) -> String {
    let n = rows.iter().position(|row| row.starts_with(text)).unwrap();
    (n + 1).to_string()
}

/// The lines a command on the row `row` changes: the row's own and, for the parent, its sub-item.
fn family(row: &str, line: &str) -> bool {
    line == row || (row.starts_with("Parent task") && line.starts_with("Child task"))
}

#[template]
#[rstest]
#[case::complete(&["complete"])]
#[case::delete(&["delete", "--yes"])]
fn complete_and_delete(#[case] command: &[&str]) {}

#[test]
fn a_filtered_list_renumbers_the_rows() {
    let reference = todo_file("table-list", &fixture());
    let unfiltered = list(&reference, &[]);
    let rows = list(&reference, &["+work"]);
    cleanup(&reference);
    let renumbered = rows
        .iter()
        .enumerate()
        .any(|(n, row)| unfiltered.iter().position(|u| u == row) != Some(n));
    assert!(renumbered, "+work must renumber some row");
}

#[rstest]
fn the_numbers_of_a_filtered_list_select_the_same_items(
    #[values(
        "+work",
        "@phone",
        "today",
        "week",
        "overdue",
        "future",
        "all",
        "+work today"
    )]
    terms: &str,
) {
    let reference = todo_file("table-rows", &fixture());
    let filters: Vec<&str> = terms.split(' ').collect();
    let rows = list(&reference, &filters);
    cleanup(&reference);
    assert!(!rows.is_empty(), "no rows for '{terms}'");

    for (n, row) in rows.iter().enumerate() {
        let n = (n + 1).to_string();
        let before = fixture();

        let file = todo_file("table-complete", &before);
        let output = rtmcli(&file, &["complete", "--filter", terms, &n]);
        assert!(output.status.success(), "{terms} {n}: {output:?}");
        let expected: Vec<String> = before
            .iter()
            .map(|line| match family(row, line) {
                true => format!("x {} {line}", day(0)),
                false => line.clone(),
            })
            .collect();
        assert_eq!(lines(&file), expected, "complete '{terms}' {n}");
        cleanup(&file);

        let file = todo_file("table-delete", &before);
        let output = rtmcli(&file, &["delete", "--filter", terms, &n, "--yes"]);
        assert!(output.status.success(), "{terms} {n}: {output:?}");
        let expected: Vec<String> = before
            .iter()
            .filter(|line| !family(row, line))
            .cloned()
            .collect();
        assert_eq!(lines(&file), expected, "delete '{terms}' {n}");
        cleanup(&file);
    }
}

#[test]
fn the_issue_example_completes_the_row_the_list_showed() {
    let before = ["Buy milk", "Call Bob +work", "Write report +work"].map(str::to_owned);
    let file = todo_file("example", &before);
    let output = rtmcli(&file, &["complete", "--filter", "+work", "1"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        lines(&file),
        [
            "Buy milk".to_owned(),
            format!("x {} Call Bob +work", day(0)),
            "Write report +work".to_owned()
        ]
    );
    cleanup(&file);
}

#[test]
fn delete_with_completed_takes_the_numbers_of_the_completed_list() {
    let file = todo_file("delete-completed", &fixture());
    let rows = list(&file, &["-c", "+work"]);
    assert_eq!(rows.len(), 1);
    let output = rtmcli(&file, &["delete", "-c", "--filter", "+work", "1", "--yes"]);
    assert!(output.status.success(), "{output:?}");
    let mut expected = fixture();
    expected.pop();
    assert_eq!(lines(&file), expected);
    cleanup(&file);

    let file = todo_file("delete-completed-past", &fixture());
    let output = rtmcli(&file, &["delete", "-c", "--filter", "+home", "1", "--yes"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(stderr(&output).contains("Error: Invalid index: 1"));
    assert_eq!(lines(&file), fixture());
    cleanup(&file);
}

#[test]
fn add_under_a_parent_takes_the_number_of_the_filtered_list() {
    let file = todo_file("add", &fixture());
    let rows = list(&file, &["@phone", "today"]);
    let n = number(&rows, "Call Bob");
    assert_ne!(n, number(&list(&file, &[]), "Call Bob"));
    let output = rtmcli(
        &file,
        &[
            "add",
            "New thing",
            "--parent",
            &n,
            "--filter",
            "@phone today",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let after = lines(&file);
    assert!(
        after.contains(&format!("{} New thing sub:{BOB}", day(0))),
        "{after:?}"
    );
    cleanup(&file);
}

#[test]
fn move_takes_both_numbers_from_the_filtered_list() {
    let file = todo_file("move", &fixture());
    let rows = list(&file, &["@phone"]);
    let (milk, bob) = (number(&rows, "Buy milk"), number(&rows, "Call Bob"));
    let output = rtmcli(
        &file,
        &["move", &milk, "--parent", &bob, "--filter", "@phone"],
    );
    assert!(output.status.success(), "{output:?}");
    let mut expected = fixture();
    expected[3] = format!("{} sub:{BOB}", expected[3]);
    assert_eq!(lines(&file), expected);
    cleanup(&file);

    let file = todo_file("move-top", &fixture());
    let child = number(&rows, "Child task");
    let output = rtmcli(&file, &["move", &child, "--top", "--filter", "@phone"]);
    assert!(output.status.success(), "{output:?}");
    let mut expected = fixture();
    expected[7] = format!("Child task @phone due:{}", day(2));
    assert_eq!(lines(&file), expected);
    cleanup(&file);
}

#[test]
fn filter_with_a_date_word_matches_the_date_word_form() {
    let file = todo_file("word-option", &fixture());
    let output = rtmcli(&file, &["complete", "--filter", "week", "2"]);
    assert!(output.status.success(), "{output:?}");
    let by_option = lines(&file);
    cleanup(&file);

    let file = todo_file("word-form", &fixture());
    let output = rtmcli(&file, &["complete", "week", "2"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(lines(&file), by_option);
    assert_ne!(by_option, fixture());
    cleanup(&file);
}

#[apply(complete_and_delete)]
fn a_uuid_must_be_a_row_of_the_filtered_list(command: &[&str]) {
    let file = todo_file("uuid-future", &fixture());
    let mut args = command.to_vec();
    args.extend(["--filter", "future", TRIP]);
    let output = rtmcli(&file, &args);
    assert!(output.status.success(), "{output:?}");
    let expected: Vec<String> = fixture()
        .into_iter()
        .filter_map(|line| match (line.contains(TRIP), command[0]) {
            (false, _) => Some(line),
            (true, "complete") => Some(format!("x {} {line}", day(0))),
            (true, _) => None,
        })
        .collect();
    assert_eq!(lines(&file), expected);
    cleanup(&file);

    let file = todo_file("uuid-outside", &fixture());
    let mut args = command.to_vec();
    args.extend(["--filter", "+work", TRIP]);
    let output = rtmcli(&file, &args);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        stderr(&output).contains(&format!("UUID {TRIP} is not in the filtered list")),
        "{output:?}"
    );
    assert_eq!(lines(&file), fixture());
    cleanup(&file);

    let file = todo_file("uuid-inside", &fixture());
    let mut args = command.to_vec();
    args.extend(["--filter", "+work", BOB]);
    let output = rtmcli(&file, &args);
    assert!(output.status.success(), "{output:?}");
    assert_ne!(lines(&file), fixture());
    cleanup(&file);
}

#[apply(complete_and_delete)]
fn a_number_past_the_filtered_rows_is_refused(command: &[&str]) {
    let file = todo_file("past", &fixture());
    let mut args = command.to_vec();
    args.extend(["--filter", "+work", "3"]);
    let output = rtmcli(&file, &args);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(stderr(&output).contains("Error: Invalid index: 3"));
    assert_eq!(lines(&file), fixture());

    let mut args = command.to_vec();
    args.push("3");
    assert!(rtmcli(&file, &args).status.success());
    cleanup(&file);
}

#[rstest]
#[case::a_date_filter_beside_the_option(&["complete", "--filter", "+work", "today", "2"], true)]
#[case::a_date_filter_for_a_number(&["complete", "--filter", "+work", "today"], true)]
#[case::two_numbers(&["complete", "--filter", "+work", "1", "2"], true)]
#[case::an_unknown_filter(&["complete", "--filter", "bogus", "1"], false)]
#[case::two_date_filters_on_complete(&["complete", "--filter", "today week", "1"], false)]
#[case::two_date_filters_on_delete(&["delete", "--filter", "today week", "1", "--yes"], false)]
#[case::a_filter_without_a_parent(&["add", "New thing", "--filter", "+work"], false)]
fn usage_errors_exit_2_and_change_nothing(#[case] args: &[&str], #[case] explains_the_rule: bool) {
    let file = todo_file("usage", &fixture());
    let output = rtmcli(&file, args);
    assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
    if explains_the_rule {
        assert!(
            stderr(&output).contains(
                "Error: with --filter, complete takes one number or UUID; put the date \
                 filter inside --filter"
            ),
            "{args:?}: {output:?}"
        );
    }
    assert_eq!(lines(&file), fixture(), "{args:?}");
    cleanup(&file);
}
