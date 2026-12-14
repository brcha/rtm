//! `uuid:` and `sub:` tags in rtmcli, on scratch files outside any repository.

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
