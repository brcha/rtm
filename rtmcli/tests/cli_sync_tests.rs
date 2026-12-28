//! rtmcli syncing a todo.txt through a git repository: scratch bare remotes and clones on local
//! paths, no network.

use rstest::rstest;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Runs rtmcli on `file` with `args`, with sync settings from the environment cleared.
fn rtmcli(file: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rtmcli"))
        .arg("-f")
        .arg(file)
        .args(args)
        .env_remove("RTM_NO_SYNC")
        .env_remove("RTM_VCS")
        .env_remove("RTM_UPDATE_URL")
        .env_remove("RTM_ARCHIVE_DAYS")
        .output()
        .unwrap()
}

fn scratch(name: &str) -> PathBuf {
    // Its own directory per call: the cases of one test run side by side.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("rtmcli sync test {pid} {call} {name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("no hooks")).unwrap();
    dir
}

/// Local config that keeps the user's global identity, signing, hooks and rerere out.
fn isolate(repo: &Path, scratch: &Path) {
    let hooks = scratch.join("no hooks");
    git(repo, &["config", "user.name", "rtm test"]);
    git(repo, &["config", "user.email", "rtm@example.com"]);
    git(repo, &["config", "commit.gpgsign", "false"]);
    git(repo, &["config", "core.hooksPath", hooks.to_str().unwrap()]);
    git(repo, &["config", "rerere.enabled", "false"]);
}

/// A bare `remote` and clones `a` and `b`, sharing a tracked `todo.txt` holding `lines`.
fn remote_and_clones(name: &str, lines: &str) -> PathBuf {
    let dir = scratch(name);
    git(&dir, &["init", "--quiet", "--bare", "remote"]);
    isolate(&dir.join("remote"), &dir);
    let hooks = format!("core.hooksPath={}", dir.join("no hooks").to_str().unwrap());
    for clone in ["a", "b"] {
        git(&dir, &["clone", "--quiet", "-c", &hooks, "remote", clone]);
        isolate(&dir.join(clone), &dir);
        if clone == "a" {
            std::fs::write(dir.join("a/todo.txt"), lines).unwrap();
            git(&dir.join("a"), &["add", "todo.txt"]);
            git(&dir.join("a"), &["commit", "--quiet", "-m", "start"]);
            git(&dir.join("a"), &["push", "--quiet", "-u", "origin", "HEAD"]);
        }
    }
    git(&dir.join("b"), &["pull", "--quiet"]);
    dir
}

/// Changes `b`'s todo.txt to `lines`, commits and pushes it.
fn push_from_b(dir: &Path, lines: &str) {
    std::fs::write(dir.join("b/todo.txt"), lines).unwrap();
    git(&dir.join("b"), &["commit", "--quiet", "-am", "from b"]);
    git(&dir.join("b"), &["push", "--quiet"]);
}

fn last_subject(repo: &Path) -> String {
    git(repo, &["log", "-1", "--format=%s"])
}

#[test]
fn add_commits_and_pushes() {
    let dir = remote_and_clones("add", "Buy milk\n");
    let output = rtmcli(&dir.join("a/todo.txt"), &["add", "Call mom"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(last_subject(&dir.join("remote")), "rtm: add Call mom");
    let listed = rtmcli(&dir.join("b/todo.txt"), &["list"]);
    assert!(String::from_utf8_lossy(&listed.stdout).contains("Call mom"));
}

#[test]
fn complete_follows_its_item_when_the_pull_renumbers() {
    let dir = remote_and_clones("renumber", "Alpha\nBravo\n");
    push_from_b(&dir, "First\nAlpha\nBravo\n");
    // Number 2 is Bravo in the list `a` saw before the pull.
    let output = rtmcli(&dir.join("a/todo.txt"), &["complete", "2"]);
    assert!(output.status.success(), "{output:?}");
    let text = std::fs::read_to_string(dir.join("a/todo.txt")).unwrap();
    let completed: Vec<_> = text.lines().filter(|l| l.starts_with("x ")).collect();
    assert_eq!(completed.len(), 1, "{text}");
    assert!(completed[0].ends_with("Bravo"), "{text}");
    assert_eq!(last_subject(&dir.join("remote")), "rtm: complete Bravo");
}

#[test]
fn complete_is_rejected_when_the_pull_changed_its_item() {
    let dir = remote_and_clones("changed", "Alpha\nBravo\n");
    push_from_b(&dir, "Alpha\nBravo, renamed\n");
    let output = rtmcli(&dir.join("a/todo.txt"), &["complete", "2"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = std::fs::read_to_string(dir.join("a/todo.txt")).unwrap();
    assert!(!text.lines().any(|l| l.starts_with("x ")), "{text}");
    assert_eq!(last_subject(&dir.join("remote")), "from b");
}

#[test]
fn delete_is_rejected_when_the_pull_removed_its_item() {
    let dir = remote_and_clones("removed", "Alpha\nBravo\n");
    push_from_b(&dir, "Alpha\n");
    let output = rtmcli(&dir.join("a/todo.txt"), &["delete", "2", "--yes"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(last_subject(&dir.join("remote")), "from b");
}

#[test]
fn add_parent_follows_its_item_when_the_pull_renumbers() {
    let dir = remote_and_clones("parent renumber", "Alpha\nBravo\n");
    push_from_b(&dir, "First\nAlpha\nBravo\n");
    // Number 2 is Bravo in the list `a` saw before the pull.
    let output = rtmcli(&dir.join("a/todo.txt"), &["add", "--parent", "2", "Sub"]);
    assert!(output.status.success(), "{output:?}");
    let text = std::fs::read_to_string(dir.join("a/todo.txt")).unwrap();
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 4, "{text}");
    let uuid = lines[2].strip_prefix("Bravo uuid:").expect(&text);
    assert!(lines[3].ends_with(&format!("Sub sub:{uuid}")), "{text}");
    assert_eq!(last_subject(&dir.join("remote")), "rtm: add Sub");
}

#[test]
fn add_parent_is_rejected_when_the_pull_changed_its_parent() {
    let dir = remote_and_clones("parent changed", "Alpha\nBravo\n");
    push_from_b(&dir, "Alpha\nBravo, renamed\n");
    let output = rtmcli(&dir.join("a/todo.txt"), &["add", "--parent", "2", "Sub"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = std::fs::read_to_string(dir.join("a/todo.txt")).unwrap();
    assert!(!text.contains("Sub"), "{text}");
    assert_eq!(last_subject(&dir.join("remote")), "from b");
}

#[test]
fn move_follows_its_items_when_the_pull_renumbers() {
    let dir = remote_and_clones("move renumber", "Alpha\nBravo\nCharlie\n");
    push_from_b(&dir, "First\nAlpha\nBravo\nCharlie\n");
    // Numbers 3 and 2 are Charlie and Bravo in the list `a` saw before the pull.
    let output = rtmcli(&dir.join("a/todo.txt"), &["move", "3", "-p", "2"]);
    assert!(output.status.success(), "{output:?}");
    let text = std::fs::read_to_string(dir.join("a/todo.txt")).unwrap();
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 4, "{text}");
    let uuid = lines[2].strip_prefix("Bravo uuid:").expect(&text);
    assert_eq!(lines[3], format!("Charlie sub:{uuid}"), "{text}");
    assert_eq!(last_subject(&dir.join("remote")), "rtm: move Charlie");
}

#[rstest]
#[case::item_changed("Alpha\nBravo, renamed\n")]
#[case::parent_changed("Alpha, renamed\nBravo\n")]
fn move_is_rejected_when_the_pull_changed_its_item_or_its_parent(#[case] pulled: &str) {
    let dir = remote_and_clones("move changed", "Alpha\nBravo\n");
    push_from_b(&dir, pulled);
    let output = rtmcli(&dir.join("a/todo.txt"), &["move", "2", "-p", "1"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = std::fs::read_to_string(dir.join("a/todo.txt")).unwrap();
    assert!(!text.contains("sub:") && !text.contains("uuid:"), "{text}");
    assert_eq!(last_subject(&dir.join("remote")), "from b");
}

#[test]
fn move_is_refused_when_the_pull_puts_the_parent_below_the_item() {
    const A: &str = "00000000-0000-0000-0000-00000000000a";
    const B: &str = "00000000-0000-0000-0000-00000000000b";
    let dir = remote_and_clones(
        "move own tree",
        &format!("Alpha uuid:{A}\nBravo uuid:{B}\nCharlie sub:{B}\n"),
    );
    push_from_b(
        &dir,
        &format!("Alpha uuid:{A}\nBravo uuid:{B} sub:{A}\nCharlie sub:{B}\n"),
    );
    let output = rtmcli(&dir.join("a/todo.txt"), &["move", "1", "-p", "3"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("an item cannot be moved under itself or an item below it"),
        "{stderr}"
    );
    assert_eq!(last_subject(&dir.join("remote")), "from b");
}

#[test]
fn no_sync_neither_commits_nor_pushes() {
    let dir = remote_and_clones("no sync", "Buy milk\n");
    let output = rtmcli(&dir.join("a/todo.txt"), &["--no-sync", "add", "Call mom"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(last_subject(&dir.join("a")), "start");
    assert!(git(&dir.join("a"), &["status", "--porcelain"]).contains("todo.txt"));
}

#[test]
fn rtm_no_sync_reads_falsey_values_as_off() {
    let dir = remote_and_clones("env", "Buy milk\n");
    let run = |value: &str, item: &str| {
        Command::new(env!("CARGO_BIN_EXE_rtmcli"))
            .arg("-f")
            .arg(dir.join("a/todo.txt"))
            .args(["add", item])
            .env("RTM_NO_SYNC", value)
            .env_remove("RTM_VCS")
            .output()
            .unwrap()
    };
    assert!(run("false", "Synced item").status.success());
    assert_eq!(last_subject(&dir.join("remote")), "rtm: add Synced item");
    assert!(run("1", "Local item").status.success());
    assert_eq!(last_subject(&dir.join("a")), "rtm: add Synced item");
}

#[test]
fn a_repository_without_a_remote_commits_quietly() {
    let dir = scratch("no remote");
    git(&dir, &["init", "--quiet"]);
    isolate(&dir, &dir);
    std::fs::write(dir.join("todo.txt"), "Buy milk\n").unwrap();
    git(&dir, &["add", "todo.txt"]);
    git(&dir, &["commit", "--quiet", "-m", "start"]);
    let output = rtmcli(&dir.join("todo.txt"), &["add", "Call mom"]);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(last_subject(&dir), "rtm: add Call mom");
}

#[test]
fn a_missing_untracked_todo_txt_is_left_alone() {
    let dir = remote_and_clones("missing", "Buy milk\n");
    let other = dir.join("a/other.txt");
    let output = rtmcli(&other, &["add", "Call mom"]);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(last_subject(&dir.join("a")), "start");
    assert_eq!(last_subject(&dir.join("remote")), "start");
}

#[test]
fn an_untracked_todo_txt_is_used_without_sync_and_a_hint() {
    let dir = remote_and_clones("untracked", "Buy milk\n");
    let other = dir.join("a/other.txt");
    std::fs::write(&other, "Buy milk\n").unwrap();
    let output = rtmcli(&other, &["add", "Call mom"]);
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("--commit-changes"));
    assert!(
        std::fs::read_to_string(&other)
            .unwrap()
            .contains("Call mom")
    );
    assert_eq!(last_subject(&dir.join("a")), "start");
}

#[test]
fn commit_changes_adds_an_untracked_todo_txt_and_syncs() {
    let dir = remote_and_clones("track", "Buy milk\n");
    let other = dir.join("a/other.txt");
    std::fs::write(&other, "Buy milk\n").unwrap();
    let output = rtmcli(&other, &["--commit-changes", "add", "Call mom"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        git(&dir.join("remote"), &["log", "-2", "--format=%s"]),
        "rtm: add Call mom\nrtm: track other.txt"
    );
}

#[test]
fn an_ignored_todo_txt_is_used_quietly_without_sync() {
    let dir = remote_and_clones("ignored", "Buy milk\n");
    std::fs::write(dir.join("a/.gitignore"), "other.txt\n").unwrap();
    let other = dir.join("a/other.txt");
    std::fs::write(&other, "Buy milk\n").unwrap();
    let output = rtmcli(&other, &["--commit-changes", "add", "Call mom"]);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(last_subject(&dir.join("a")), "start");
}

#[test]
fn outside_changes_stop_rtmcli() {
    let dir = remote_and_clones("modified", "Buy milk\n");
    let todo = dir.join("a/todo.txt");
    std::fs::write(&todo, "Buy milk\nBy hand\n").unwrap();
    let output = rtmcli(&todo, &["list"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("--commit-changes"));
    assert_eq!(
        std::fs::read_to_string(&todo).unwrap(),
        "Buy milk\nBy hand\n"
    );
    assert_eq!(last_subject(&dir.join("a")), "start");
}

#[test]
fn commit_changes_commits_outside_changes_first() {
    let dir = remote_and_clones("commit changes", "Buy milk\n");
    let todo = dir.join("a/todo.txt");
    std::fs::write(&todo, "Buy milk\nBy hand\n").unwrap();
    let output = rtmcli(&todo, &["--commit-changes", "add", "Call mom"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        git(&dir.join("remote"), &["log", "-2", "--format=%s"]),
        "rtm: add Call mom\nrtm: commit outside changes"
    );
}

#[test]
fn no_sync_skips_the_check_for_outside_changes() {
    let dir = remote_and_clones("no sync modified", "Buy milk\n");
    let todo = dir.join("a/todo.txt");
    std::fs::write(&todo, "Buy milk\nBy hand\n").unwrap();
    let output = rtmcli(&todo, &["--no-sync", "list"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(last_subject(&dir.join("a")), "start");
}

#[test]
fn a_conflicted_repository_stops_rtmcli() {
    let dir = remote_and_clones("conflict", "Alpha\n");
    push_from_b(&dir, "Alpha from b\n");
    std::fs::write(dir.join("a/todo.txt"), "Alpha from a\n").unwrap();
    git(&dir.join("a"), &["commit", "--quiet", "-am", "from a"]);
    let pull = Command::new("git")
        .current_dir(dir.join("a"))
        .args(["pull", "--quiet", "--rebase"])
        .output()
        .unwrap();
    assert!(!pull.status.success());
    let output = rtmcli(&dir.join("a/todo.txt"), &["list"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("resolve them by hand"));
}

#[test]
fn offline_changes_are_still_saved_and_committed() {
    let dir = remote_and_clones("offline", "Buy milk\n");
    let missing = dir.join("missing");
    git(
        &dir.join("a"),
        &["remote", "set-url", "origin", missing.to_str().unwrap()],
    );
    let output = rtmcli(&dir.join("a/todo.txt"), &["add", "Call mom"]);
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("Not synced"));
    assert_eq!(last_subject(&dir.join("a")), "rtm: add Call mom");
}

#[test]
fn the_sync_command_fails_when_it_cannot_sync() {
    let dir = remote_and_clones("sync command", "Buy milk\n");
    let synced = rtmcli(&dir.join("a/todo.txt"), &["sync"]);
    assert!(synced.status.success(), "{synced:?}");
    assert!(String::from_utf8_lossy(&synced.stdout).contains("Synced"));
    let missing = dir.join("missing");
    git(
        &dir.join("a"),
        &["remote", "set-url", "origin", missing.to_str().unwrap()],
    );
    let offline = rtmcli(&dir.join("a/todo.txt"), &["sync"]);
    assert_eq!(offline.status.code(), Some(1), "{offline:?}");
}

#[test]
fn a_directory_used_by_two_vcss_needs_a_choice() {
    let dir = remote_and_clones("ambiguous", "Buy milk\n");
    std::fs::create_dir(dir.join("a/.pijul")).unwrap();
    let output = rtmcli(&dir.join("a/todo.txt"), &["list"]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let chosen = rtmcli(&dir.join("a/todo.txt"), &["--vcs", "git", "list"]);
    assert!(chosen.status.success(), "{chosen:?}");
}

#[test]
fn commit_changes_never_commits_a_deleted_todo_txt() {
    let dir = remote_and_clones("deleted", "Buy milk\n");
    let todo = dir.join("a/todo.txt");
    std::fs::remove_file(&todo).unwrap();
    let output = rtmcli(&todo, &["--commit-changes", "list"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(last_subject(&dir.join("a")), "start");
}

const WITH_DONE: &str = "Buy milk\nx 2026-01-02 Pay rent\n";

/// The files the last commit of `repo` changed.
fn last_files(repo: &Path) -> String {
    git(repo, &["show", "--name-only", "--format=", "HEAD"])
}

#[test]
fn archive_commits_the_file_and_its_archive_together() {
    let dir = remote_and_clones("archive", WITH_DONE);
    let output = rtmcli(&dir.join("a/todo.txt"), &["archive"]);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let remote = dir.join("remote");
    assert_eq!(last_subject(&remote), "rtm: archive Pay rent");
    assert_eq!(last_files(&remote), "done.txt\ntodo.txt");
}

#[test]
fn an_edited_archive_stops_archive_until_commit_changes() {
    let dir = remote_and_clones("archive edited", WITH_DONE);
    let a = dir.join("a");
    let todo = a.join("todo.txt");
    std::fs::write(a.join("done.txt"), "x 2025-12-01 Old\n").unwrap();
    git(&a, &["add", "done.txt"]);
    git(&a, &["commit", "--quiet", "-m", "archive"]);
    std::fs::write(a.join("done.txt"), "x 2025-12-01 Old\nBy hand\n").unwrap();

    let output = rtmcli(&todo, &["archive"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("done.txt") && stderr.contains("--commit-changes"),
        "{stderr}"
    );
    assert_eq!(std::fs::read_to_string(&todo).unwrap(), WITH_DONE);
    assert_eq!(last_subject(&a), "archive");

    let output = rtmcli(&todo, &["--commit-changes", "archive"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        git(&dir.join("remote"), &["log", "-2", "--format=%s"]),
        "rtm: archive Pay rent\nrtm: commit outside changes"
    );
    assert_eq!(
        std::fs::read_to_string(a.join("done.txt")).unwrap(),
        "x 2025-12-01 Old\nBy hand\nx 2026-01-02 Pay rent\n"
    );
}

#[test]
fn an_ignored_archive_is_left_out_with_a_note() {
    let dir = remote_and_clones("archive ignored", WITH_DONE);
    let a = dir.join("a");
    std::fs::write(a.join(".gitignore"), "done.txt\n").unwrap();
    git(&a, &["add", ".gitignore"]);
    git(&a, &["commit", "--quiet", "-m", "ignore"]);

    let output = rtmcli(&a.join("todo.txt"), &["archive"]);
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("done.txt' is ignored by Git"), "{stderr}");
    assert_eq!(last_files(&dir.join("remote")), "todo.txt");
    assert_eq!(
        std::fs::read_to_string(a.join("done.txt")).unwrap(),
        "x 2026-01-02 Pay rent\n"
    );
}

/// A parent and its sub-item, so both link tags are in the file.
const LINKED: &str = "Alpha uuid:00000000-0000-0000-0000-00000000000a\n\
    Bravo uuid:00000000-0000-0000-0000-00000000000b sub:00000000-0000-0000-0000-00000000000a\n";

#[test]
fn the_complete_subject_leaves_link_tags_out() {
    let dir = remote_and_clones("linked complete", LINKED);
    let output = rtmcli(&dir.join("a/todo.txt"), &["complete", "2"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(last_subject(&dir.join("remote")), "rtm: complete Bravo");
}

#[rstest]
#[case::one_tree(LINKED.to_owned(), "rtm: complete Alpha")]
#[case::two_trees(format!("{LINKED}Charlie\n"), "rtm: complete 3 items")]
fn the_complete_subject_names_one_tree_and_counts_the_items_of_several(
    #[case] lines: String,
    #[case] subject: &str,
) {
    let dir = remote_and_clones("tree subject", &lines);
    let output = rtmcli(&dir.join("a/todo.txt"), &["complete", "all"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(last_subject(&dir.join("remote")), subject);
}

#[test]
fn the_delete_subject_leaves_link_tags_out() {
    let dir = remote_and_clones("linked delete", LINKED);
    let output = rtmcli(&dir.join("a/todo.txt"), &["delete", "2", "--yes"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(last_subject(&dir.join("remote")), "rtm: delete Bravo");
}

const REPEATED: &str = "Alpha uuid:00000000-0000-0000-0000-00000000000a\n\
    Bravo uuid:00000000-0000-0000-0000-00000000000a\n";

#[test]
fn fix_uuids_commits_and_pushes() {
    let dir = remote_and_clones("fix uuids", REPEATED);
    let output = rtmcli(&dir.join("a/todo.txt"), &["fix-uuids"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        last_subject(&dir.join("remote")),
        "rtm: remove repeated uuids"
    );
}

#[test]
fn a_write_refused_for_a_repeated_uuid_creates_no_commit() {
    let dir = remote_and_clones("refused write", REPEATED);
    let output = rtmcli(&dir.join("a/todo.txt"), &["add", "Call mom"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(last_subject(&dir.join("a")), "start");
    assert_eq!(git(&dir.join("a"), &["status", "--porcelain"]), "");
}

#[test]
fn fix_cycles_commits_and_pushes() {
    let dir = remote_and_clones(
        "fix cycles",
        "Alpha uuid:00000000-0000-0000-0000-00000000000a \
         sub:00000000-0000-0000-0000-00000000000a\n",
    );
    let output = rtmcli(&dir.join("a/todo.txt"), &["fix-cycles"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(last_subject(&dir.join("remote")), "rtm: remove link cycles");
}

#[test]
fn fix_parents_commits_and_pushes() {
    let dir = remote_and_clones(
        "fix parents",
        "Alpha sub:00000000-0000-0000-0000-00000000000a\n",
    );
    let output = rtmcli(&dir.join("a/todo.txt"), &["fix-parents"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        last_subject(&dir.join("remote")),
        "rtm: remove missing parents"
    );
}

#[test]
fn the_move_subject_leaves_link_tags_out() {
    let dir = remote_and_clones("linked move", LINKED);
    let output = rtmcli(&dir.join("a/todo.txt"), &["move", "2", "--top"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(last_subject(&dir.join("remote")), "rtm: move Bravo");
}

#[test]
fn a_move_that_changes_nothing_commits_nothing() {
    let dir = remote_and_clones("move nothing", LINKED);
    let output = rtmcli(&dir.join("a/todo.txt"), &["move", "1", "--top"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(last_subject(&dir.join("remote")), "start");
}
