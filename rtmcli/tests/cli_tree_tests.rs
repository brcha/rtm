use chrono::Local;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const U1: &str = "00000000-0000-0000-0000-000000000001";
const U2: &str = "00000000-0000-0000-0000-000000000002";

/// A sub-item written before its parent, and an unrelated item inside the tree's lines, so that
/// tree order and file order differ at every row but the last.
fn tree() -> String {
    format!(
        "Empty the bag sub:{U2}\n\
         Clean the house uuid:{U1}\n\
         Buy milk\n\
         Vacuum uuid:{U2} sub:{U1}\n\
         Dust sub:{U1}\n\
         x 2026-12-01 Sweep sub:{U1}\n"
    )
}

fn todo_file(name: &str, content: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rtmcli-tree-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("todo.txt");
    fs::write(&file, content).unwrap();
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
        .env_remove("RTM_NO_SYNC")
        .env_remove("RTM_VCS")
        .env_remove("RTM_UPDATE_URL")
        .env_remove("RTM_ARCHIVE_DAYS")
        .env_remove("TODOTXT")
        .output()
        .unwrap()
}

/// The lines a successful command prints after the header of `list`.
fn rows(output: &Output) -> Vec<String> {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout.clone())
        .unwrap()
        .lines()
        .skip(1)
        .map(str::to_owned)
        .collect()
}

fn file_lines(file: &Path) -> Vec<String> {
    fs::read_to_string(file)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn list_prints_the_tree() {
    let file = todo_file("list", &tree());
    assert_eq!(
        rows(&rtmcli(&file, &["list"])),
        [
            format!("1. Clean the house uuid:{U1}"),
            format!("2.   Vacuum uuid:{U2} sub:{U1}"),
            format!("3.     Empty the bag sub:{U2}"),
            format!("4.   Dust sub:{U1}"),
            "5. Buy milk".to_owned(),
        ]
    );
    cleanup(&file);
}

#[test]
fn list_completed_puts_a_done_sub_item_at_the_top() {
    let file = todo_file("list-done", &tree());
    assert_eq!(
        rows(&rtmcli(&file, &["list", "-c"])),
        [format!("1. x 2026-12-01 Sweep sub:{U1}")]
    );
    cleanup(&file);
}

#[test]
fn list_hangs_an_item_under_its_nearest_listed_parent() {
    let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
    let content = format!(
        "Order paint due:{today} sub:{U2}\n\
         Renovate due:{today} uuid:{U1}\n\
         Choose a colour uuid:{U2} sub:{U1}\n"
    );
    let file = todo_file("list-date", &content);
    assert_eq!(
        rows(&rtmcli(&file, &["list", "today"])),
        [
            format!("1. Renovate due:{today} uuid:{U1}"),
            format!("2.   Order paint due:{today} sub:{U2}"),
        ]
    );
    cleanup(&file);
}

#[test]
fn list_right_aligns_the_numbers_of_ten_rows() {
    let mut content = format!("Parent uuid:{U1}\n");
    for n in 1..=9 {
        content += &format!("Child {n} sub:{U1}\n");
    }
    let file = todo_file("list-ten", &content);
    let mut expected = vec![format!(" 1. Parent uuid:{U1}")];
    for n in 1..=9 {
        expected.push(format!("{:>2}.   Child {n} sub:{U1}", n + 1));
    }
    assert_eq!(rows(&rtmcli(&file, &["list"])), expected);
    cleanup(&file);
}

#[test]
fn complete_takes_the_number_list_prints() {
    let file = todo_file("complete", &tree());
    let before = file_lines(&file);
    let output = rtmcli(&file, &["complete", "3"]);
    assert!(output.status.success(), "{output:?}");
    let after = file_lines(&file);
    assert!(after[0].starts_with("x "), "{after:?}");
    assert!(after[0].contains("Empty the bag"), "{after:?}");
    assert_eq!(after[1..], before[1..]);
    cleanup(&file);
}

#[test]
fn complete_with_a_date_filter_takes_the_number_of_that_list() {
    let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
    let content = format!(
        "Order paint due:{today} sub:{U2}\n\
         Renovate due:{today} uuid:{U1}\n\
         Choose a colour uuid:{U2} sub:{U1}\n"
    );
    let file = todo_file("complete-date", &content);
    let before = file_lines(&file);
    let output = rtmcli(&file, &["complete", "today", "2"]);
    assert!(output.status.success(), "{output:?}");
    let after = file_lines(&file);
    assert!(after[0].starts_with("x "), "{after:?}");
    assert!(after[0].contains("Order paint"), "{after:?}");
    assert_eq!(after[1..], before[1..]);
    cleanup(&file);
}

#[test]
fn delete_takes_the_number_list_prints() {
    let file = todo_file("delete", &tree());
    let mut expected = file_lines(&file);
    let dust = expected.remove(4);
    assert!(dust.starts_with("Dust"));
    let output = rtmcli(&file, &["delete", "4", "--yes"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(file_lines(&file), expected);
    cleanup(&file);
}
