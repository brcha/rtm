//! `uuid:` and `sub:` tags in rtmcli, on scratch files outside any repository.

use chrono::Local;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const TYPED: [&str; 2] = [
    "Buy bread uuid:00000000-0000-0000-0000-000000000001",
    "Buy bread sub:00000000-0000-0000-0000-000000000001",
];

const REFUSAL: &str = "Error: uuid: and sub: tags are set by linking items and cannot be typed";

/// rtmcli on `file` with `args`, with settings from the environment cleared.
fn command(file: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rtmcli"));
    command
        .arg("-f")
        .arg(file)
        .args(args)
        .env_remove("TODOTXT")
        .env_remove("RTM_NO_SYNC")
        .env_remove("RTM_VCS")
        .env_remove("RTM_UPDATE_URL")
        .env_remove("RTM_ARCHIVE_DAYS");
    command
}

fn rtmcli(file: &Path, args: &[&str]) -> Output {
    command(file, args).output().unwrap()
}

/// The `todo.txt` of a fresh scratch directory, not yet created.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rtmcli uuids test {} {name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("todo.txt")
}

fn assert_refused(output: &Output) {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(REFUSAL), "{stderr}");
}

#[test]
fn add_refuses_a_typed_link_tag() {
    let file = scratch("typed tag");
    std::fs::write(&file, "Buy milk\n").unwrap();
    for line in TYPED {
        assert_refused(&rtmcli(&file, &["add", line]));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Buy milk\n");
    }
}

#[test]
fn add_refusing_a_typed_link_tag_creates_no_file() {
    let file = scratch("typed tag, no file");
    for line in TYPED {
        assert_refused(&rtmcli(&file, &["add", line]));
        assert!(!file.exists());
    }
}

/// Two items with one uuid above a sub-item, and a done item `archive` would move.
const REPEATED: &str = "Clean the house uuid:00000000-0000-0000-0000-000000000001\n\
    Vacuum sub:00000000-0000-0000-0000-000000000001\n\
    Copied line +home uuid:00000000-0000-0000-0000-000000000001\n\
    x 2026-01-05 Dust\n";

fn repeated(name: &str) -> PathBuf {
    let file = scratch(name);
    std::fs::write(&file, REPEATED).unwrap();
    file
}

fn assert_names_the_items(stderr: &str) {
    for expected in [
        "share a uuid",
        "  Clean the house uuid:00000000-0000-0000-0000-000000000001\n",
        "  Copied line +home uuid:00000000-0000-0000-0000-000000000001\n",
        "rtmcli fix-uuids",
    ] {
        assert!(stderr.contains(expected), "{expected:?} in {stderr}");
    }
}

#[test]
fn write_commands_refuse_a_repeated_uuid() {
    let file = repeated("write");
    for args in [
        &["add", "Buy milk"][..],
        &["add", "--parent", "1", "Buy soap"],
        &["move", "1", "--top"],
        &["complete", "1"],
        &["delete", "1", "--yes"],
        &["archive"],
    ] {
        let output = rtmcli(&file, args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.starts_with("Error: items in "), "{stderr}");
        assert!(stderr.ends_with("Nothing was changed.\n"), "{stderr}");
        assert_names_the_items(&stderr);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), REPEATED);
        assert!(!file.with_file_name("done.txt").exists(), "{args:?}");
    }
}

#[test]
fn read_commands_warn_about_a_repeated_uuid() {
    let file = repeated("read");
    for (command, shown) in [
        ("list", "Clean the house"),
        ("projects", "+home (1)"),
        ("contexts", "No contexts found."),
    ] {
        let output = rtmcli(&file, &[command]);
        assert!(output.status.success(), "{command}: {output:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains(shown), "{command}: {stdout}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.starts_with("Warning: items in "), "{stderr}");
        assert_names_the_items(&stderr);
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), REPEATED);
}

#[test]
fn fix_uuids_keeps_the_first_items_uuid() {
    let file = repeated("fix");
    let fixed = REPEATED.replace("+home uuid:00000000-0000-0000-0000-000000000001", "+home");
    let output = rtmcli(&file, &["fix-uuids"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "Removed the uuid from 1 item(s) in '{}':\n  Copied line +home\n",
            file.display()
        )
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), fixed);

    let again = rtmcli(&file, &["fix-uuids"]);
    assert!(again.status.success(), "{again:?}");
    assert_eq!(
        String::from_utf8_lossy(&again.stdout),
        format!("No repeated uuids in '{}'\n", file.display())
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), fixed);
}

#[test]
fn complete_gives_the_next_occurrence_copies_of_the_sub_items() {
    let file = scratch("copied sub-items");
    let parent = "00000000-0000-0000-0000-000000000001";
    let original = [
        format!("Clean the house rec:1w uuid:{parent}"),
        format!("Vacuum sub:{parent}"),
        format!("Dust sub:{parent}"),
    ];
    std::fs::write(&file, format!("{}\n", original.join("\n"))).unwrap();
    let output = rtmcli(&file, &["complete", "1"]);
    assert!(output.status.success(), "{output:?}");
    let saved = std::fs::read_to_string(&file).unwrap();
    let lines: Vec<&str> = saved.lines().collect();
    let [completed, vacuum, dust, next, vacuum_copy, dust_copy] = lines[..] else {
        panic!("three added lines: {lines:?}");
    };
    assert!(completed.starts_with("x "), "{completed}");
    assert!(completed.ends_with(&original[0]), "{completed}");
    for (sub, line) in [vacuum, dust].into_iter().zip(&original[1..]) {
        assert!(sub.starts_with("x "), "{sub}");
        assert!(sub.ends_with(line.as_str()), "{sub}");
    }
    let uuid = next
        .split_whitespace()
        .find_map(|word| word.strip_prefix("uuid:"))
        .expect("the next occurrence has a uuid");
    assert_ne!(uuid, parent);
    for (copy, description) in [(vacuum_copy, "Vacuum"), (dust_copy, "Dust")] {
        assert!(!copy.starts_with("x "), "{copy}");
        assert!(
            copy.ends_with(&format!(" {description} sub:{uuid}")),
            "{copy}"
        );
    }
}

#[test]
fn complete_of_a_parent_completes_and_prints_its_tree() {
    let file = scratch("completed tree");
    let original = [
        "Clean the house uuid:00000000-0000-0000-0000-000000000001",
        "Vacuum uuid:00000000-0000-0000-0000-000000000002 \
         sub:00000000-0000-0000-0000-000000000001",
        "Empty the bag sub:00000000-0000-0000-0000-000000000002",
        "Buy milk",
    ];
    std::fs::write(&file, format!("{}\n", original.join("\n"))).unwrap();
    let today = Local::now().date_naive();
    let output = rtmcli(&file, &["complete", "1"]);
    assert!(output.status.success(), "{output:?}");
    let [house, vacuum, bag] =
        [original[0], original[1], original[2]].map(|line| format!("x {today} {line}"));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "Completed 3 item(s) in '{}':\n{house}\n  {vacuum}\n    {bag}\n",
            file.display()
        )
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        format!("{house}\n{vacuum}\n{bag}\nBuy milk\n")
    );
}

#[test]
fn complete_by_filter_does_not_depend_on_the_order_of_a_tree() {
    let parent = "House uuid:00000000-0000-0000-0000-000000000001";
    let sub = "Water rec:1d sub:00000000-0000-0000-0000-000000000001";
    let [mut parent_first, mut sub_first] = [
        ("parent first", [parent, sub]),
        ("sub first", [sub, parent]),
    ]
    .map(|(name, lines)| {
        let file = scratch(name);
        std::fs::write(&file, format!("{}\n", lines.join("\n"))).unwrap();
        let output = rtmcli(&file, &["complete", "all"]);
        assert!(output.status.success(), "{output:?}");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let printed: Vec<&str> = stdout.lines().collect();
        let [count, first, second] = printed[..] else {
            panic!("one tree of two: {stdout}");
        };
        assert!(count.starts_with("Completed 2 item(s) "), "{count}");
        assert!(first.ends_with(parent), "{first}");
        assert!(
            second.starts_with("  x ") && second.ends_with(sub),
            "{second}"
        );
        let saved = std::fs::read_to_string(&file).unwrap();
        saved.lines().map(String::from).collect::<Vec<_>>()
    });
    parent_first.sort();
    sub_first.sort();
    // One next occurrence of the sub-item, and the same lines.
    assert_eq!(parent_first.len(), 3, "{parent_first:?}");
    assert_eq!(parent_first, sub_first);
}

/// A cycle of two, an item below one of them and a done item `archive` would move.
const CYCLE: &str = "Paint uuid:00000000-0000-0000-0000-000000000001 \
    sub:00000000-0000-0000-0000-000000000002\n\
    Sand uuid:00000000-0000-0000-0000-000000000002 sub:00000000-0000-0000-0000-000000000001\n\
    Buy paper +home sub:00000000-0000-0000-0000-000000000001\n\
    x 2026-01-05 Dust\n";

const PAINT: &str = "Paint uuid:00000000-0000-0000-0000-000000000001";
const SAND: &str = "Sand uuid:00000000-0000-0000-0000-000000000002";

fn cycle(name: &str) -> PathBuf {
    let file = scratch(name);
    std::fs::write(&file, CYCLE).unwrap();
    file
}

fn assert_names_the_cycle(stderr: &str) {
    for expected in [
        "form a cycle through:\n",
        &format!("  {PAINT} sub:00000000-0000-0000-0000-000000000002\n"),
        &format!("  {SAND} sub:00000000-0000-0000-0000-000000000001\n"),
        "rtmcli fix-cycles",
    ] {
        assert!(stderr.contains(expected), "{expected:?} in {stderr}");
    }
    assert!(!stderr.contains("Buy paper"), "{stderr}");
}

#[test]
fn write_commands_refuse_a_link_cycle() {
    let file = cycle("refused write");
    for args in [
        &["add", "Buy milk"][..],
        &["add", "--parent", "1", "Buy soap"],
        &["move", "1", "--top"],
        &["complete", "1"],
        &["delete", "1", "--yes"],
        &["archive"],
    ] {
        let output = rtmcli(&file, args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.starts_with("Error: sub: links in "), "{stderr}");
        assert!(stderr.ends_with("Nothing was changed.\n"), "{stderr}");
        assert_names_the_cycle(&stderr);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), CYCLE);
        assert!(!file.with_file_name("done.txt").exists(), "{args:?}");
    }
}

#[test]
fn read_commands_warn_about_a_link_cycle() {
    let file = cycle("warned read");
    for (command, shown) in [
        ("list", "Buy paper"),
        ("projects", "+home (1)"),
        ("contexts", "No contexts found."),
    ] {
        let output = rtmcli(&file, &[command]);
        assert!(output.status.success(), "{command}: {output:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains(shown), "{command}: {stdout}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.starts_with("Warning: sub: links in "), "{stderr}");
        assert_names_the_cycle(&stderr);
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), CYCLE);
}

#[test]
fn fix_cycles_removes_the_links_and_keeps_the_uuids() {
    let file = cycle("fixed");
    let fixed = CYCLE
        .replace(" sub:00000000-0000-0000-0000-000000000002", "")
        .replace(
            &format!("{SAND} sub:00000000-0000-0000-0000-000000000001"),
            SAND,
        );
    let output = rtmcli(&file, &["fix-cycles"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "Removed the sub: tag from 2 item(s) in '{}':\n  {PAINT}\n  {SAND}\n",
            file.display()
        )
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), fixed);

    let again = rtmcli(&file, &["fix-cycles"]);
    assert!(again.status.success(), "{again:?}");
    assert_eq!(
        String::from_utf8_lossy(&again.stdout),
        format!("No link cycles in '{}'\n", file.display())
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), fixed);

    let added = rtmcli(&file, &["add", "Buy milk"]);
    assert!(added.status.success(), "{added:?}");
}

#[test]
fn a_repeated_uuid_is_reported_and_fixed_before_a_link_cycle() {
    let file = scratch("both problems");
    let both = format!(
        "{PAINT} sub:00000000-0000-0000-0000-000000000002\n\
         {SAND} sub:00000000-0000-0000-0000-000000000001\n\
         Clean the house uuid:00000000-0000-0000-0000-000000000003\n\
         Copied line uuid:00000000-0000-0000-0000-000000000003\n"
    );
    std::fs::write(&file, &both).unwrap();
    for args in [&["add", "Buy milk"][..], &["fix-cycles"]] {
        let output = rtmcli(&file, args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.starts_with("Error: items in "), "{stderr}");
        assert!(!stderr.contains("form a cycle"), "{stderr}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), both);
    }

    let fixed = rtmcli(&file, &["fix-uuids"]);
    assert!(fixed.status.success(), "{fixed:?}");
    let output = rtmcli(&file, &["add", "Buy milk"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_names_the_cycle(&String::from_utf8_lossy(&output.stderr));
}

/// A parent and its sub-item, an item whose parent is not in the file with an item below it, and
/// a done item `archive` would move.
const MISSING: &str = "Clean the house uuid:00000000-0000-0000-0000-000000000001\n\
    Vacuum sub:00000000-0000-0000-0000-000000000001\n\
    Lost +home uuid:00000000-0000-0000-0000-000000000002 sub:00000000-0000-0000-0000-00000000000f\n\
    Below the lost one sub:00000000-0000-0000-0000-000000000002\n\
    x 2026-01-05 Dust\n";

const LOST: &str = "Lost +home uuid:00000000-0000-0000-0000-000000000002";

fn missing(name: &str) -> PathBuf {
    let file = scratch(name);
    std::fs::write(&file, MISSING).unwrap();
    file
}

fn assert_names_the_missing_parent(stderr: &str) {
    for expected in [
        "names a parent that is not in the file, on:\n",
        &format!("  {LOST} sub:00000000-0000-0000-0000-00000000000f\n"),
        "rtmcli fix-parents",
    ] {
        assert!(stderr.contains(expected), "{expected:?} in {stderr}");
    }
    for other in ["Vacuum", "Below the lost one"] {
        assert!(!stderr.contains(other), "{stderr}");
    }
}

#[test]
fn write_commands_refuse_a_missing_parent() {
    let file = missing("missing write");
    for args in [
        &["add", "Buy milk"][..],
        &["add", "--parent", "1", "Buy soap"],
        &["move", "1", "--top"],
        &["complete", "1"],
        &["delete", "1", "--yes"],
        &["archive"],
    ] {
        let output = rtmcli(&file, args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.starts_with("Error: sub: in "), "{stderr}");
        assert!(stderr.ends_with("Nothing was changed.\n"), "{stderr}");
        assert_names_the_missing_parent(&stderr);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), MISSING);
        assert!(!file.with_file_name("done.txt").exists(), "{args:?}");
    }
}

#[test]
fn read_commands_warn_about_a_missing_parent() {
    let file = missing("missing read");
    for (command, shown) in [
        ("list", "Lost"),
        ("projects", "+home (2)"),
        ("contexts", "No contexts found."),
    ] {
        let output = rtmcli(&file, &[command]);
        assert!(output.status.success(), "{command}: {output:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains(shown), "{command}: {stdout}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.starts_with("Warning: sub: in "), "{stderr}");
        assert_names_the_missing_parent(&stderr);
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), MISSING);
}

#[test]
fn fix_parents_removes_the_tag_and_keeps_the_uuid() {
    let file = missing("missing fixed");
    let fixed = MISSING.replace(" sub:00000000-0000-0000-0000-00000000000f", "");
    let output = rtmcli(&file, &["fix-parents"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "Removed the sub: tag from 1 item(s) in '{}':\n  {LOST}\n",
            file.display()
        )
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), fixed);

    let again = rtmcli(&file, &["fix-parents"]);
    assert!(again.status.success(), "{again:?}");
    assert_eq!(
        String::from_utf8_lossy(&again.stdout),
        format!("No missing parents in '{}'\n", file.display())
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), fixed);

    let added = rtmcli(&file, &["add", "Buy milk"]);
    assert!(added.status.success(), "{added:?}");
}

#[test]
fn a_missing_parent_is_reported_and_fixed_after_the_other_two_problems() {
    let file = scratch("three problems");
    let all = format!(
        "{PAINT} sub:00000000-0000-0000-0000-000000000002\n\
         {SAND} sub:00000000-0000-0000-0000-000000000001\n\
         Clean the house uuid:00000000-0000-0000-0000-000000000003\n\
         Copied line uuid:00000000-0000-0000-0000-000000000003\n\
         Lost sub:00000000-0000-0000-0000-00000000000f\n"
    );
    std::fs::write(&file, &all).unwrap();
    for args in [&["add", "Buy milk"][..], &["fix-parents"]] {
        let output = rtmcli(&file, args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.starts_with("Error: items in "), "{stderr}");
        assert!(!stderr.contains("form a cycle"), "{stderr}");
        assert!(!stderr.contains("names a parent"), "{stderr}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), all);
    }

    let fixed = rtmcli(&file, &["fix-uuids"]);
    assert!(fixed.status.success(), "{fixed:?}");
    let unique = std::fs::read_to_string(&file).unwrap();
    for args in [&["add", "Buy milk"][..], &["fix-parents"]] {
        let output = rtmcli(&file, args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.starts_with("Error: sub: links in "), "{stderr}");
        assert!(!stderr.contains("names a parent"), "{stderr}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), unique);
    }

    let fixed = rtmcli(&file, &["fix-cycles"]);
    assert!(fixed.status.success(), "{fixed:?}");
    let output = rtmcli(&file, &["add", "Buy milk"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.starts_with("Error: sub: in "), "{stderr}");
    assert!(stderr.contains("  Lost sub:"), "{stderr}");

    let fixed = rtmcli(&file, &["fix-parents"]);
    assert!(fixed.status.success(), "{fixed:?}");
    let added = rtmcli(&file, &["add", "Buy milk"]);
    assert!(added.status.success(), "{added:?}");
}

#[test]
fn delete_refuses_a_uuid_repeated_during_its_question() {
    let file = scratch("asking");
    std::fs::write(&file, "Clean the house\n").unwrap();
    let mut child = command(&file, &["delete", "1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.as_mut().unwrap();
    let mut shown = Vec::new();
    let mut byte = [0];
    while !shown.ends_with(b"Delete? [y/N] ") {
        assert_eq!(stdout.read(&mut byte).unwrap(), 1, "no question: {shown:?}");
        shown.push(byte[0]);
    }

    std::fs::write(&file, REPEATED).unwrap();
    child.stdin.take().unwrap().write_all(b"y\n").unwrap();

    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_names_the_items(&String::from_utf8_lossy(&output.stderr));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), REPEATED);
}
