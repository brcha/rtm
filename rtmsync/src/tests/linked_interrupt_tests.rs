//! A sync stopped between its writes is finished by the next operation, whatever it left.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;
use crate::{Change, Checked, check};

const MERGED: &str = "zero\none\ntwo\n";

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn isolate(repo: &Path, scratch: &Path) {
    let hooks = scratch.join("no hooks");
    git(repo, &["config", "user.name", "rtm test"]);
    git(repo, &["config", "user.email", "rtm@example.com"]);
    git(repo, &["config", "commit.gpgsign", "false"]);
    git(repo, &["config", "core.hooksPath", hooks.to_str().unwrap()]);
    git(repo, &["config", "rerere.enabled", "false"]);
}

/// A bare `remote` and clones `a` and `b` of it, sharing `sub/todo.txt` ("one") and `other.txt`.
fn clones(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rtmsync interrupt {} {name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("no hooks")).unwrap();
    git(&dir, &["init", "--quiet", "--bare", "remote"]);
    isolate(&dir.join("remote"), &dir);
    let hooks = format!("core.hooksPath={}", dir.join("no hooks").to_str().unwrap());
    for clone in ["a", "b"] {
        git(&dir, &["clone", "--quiet", "-c", &hooks, "remote", clone]);
        isolate(&dir.join(clone), &dir);
    }
    let (a, b) = (dir.join("a"), dir.join("b"));
    std::fs::create_dir(a.join("sub")).unwrap();
    std::fs::write(a.join("sub/todo.txt"), "one\n").unwrap();
    std::fs::write(a.join("other.txt"), "other\n").unwrap();
    git(&a, &["add", "sub/todo.txt", "other.txt"]);
    git(&a, &["commit", "--quiet", "-m", "one"]);
    git(&a, &["push", "--quiet", "-u", "origin", "HEAD"]);
    git(&b, &["pull", "--quiet"]);
    dir
}

/// `clones`, then `b` appends "two" and pushes, and `a` prepends "zero" and commits, so that `a`
/// is behind and ahead, and the two changes merge without a conflict.
fn diverged(name: &str) -> PathBuf {
    let dir = clones(name);
    let (a, b) = (dir.join("a"), dir.join("b"));
    std::fs::write(b.join("sub/todo.txt"), "one\ntwo\n").unwrap();
    git(&b, &["commit", "--quiet", "-am", "two"]);
    git(&b, &["push", "--quiet"]);
    std::fs::write(a.join("sub/todo.txt"), "zero\none\n").unwrap();
    let change = Change::Add("zero".parse().unwrap());
    Vcs::Git.commit(&a.join("sub/todo.txt"), &change).unwrap();
    dir
}

enum Stop {
    Record,
    Emptied,
    HalfWritten,
    Removed,
    FilesWritten,
    BranchMoved,
}

/// Runs the first writes of a sync on `a` of `diverged`, up to `stop`, and nothing after.
fn stopped_sync(name: &str, stop: Stop) -> PathBuf {
    let dir = diverged(name);
    let a = dir.join("a");
    let todo = a.join("sub/todo.txt");
    let repository = Repository::open(&a).unwrap();
    let prepared = prepare(&repository).unwrap();
    let target = prepared.target.unwrap();
    write_record(&repository, prepared.local, target).unwrap();
    match stop {
        Stop::Record => {}
        Stop::Emptied => std::fs::write(&todo, "").unwrap(),
        Stop::HalfWritten => {
            let full = git(&a, &["show", &format!("{target}:sub/todo.txt")]);
            std::fs::write(&todo, &full[..full.len() / 2]).unwrap();
        }
        Stop::Removed => std::fs::remove_file(&todo).unwrap(),
        Stop::FilesWritten => checkout_target(&repository, target).unwrap(),
        Stop::BranchMoved => {
            checkout_target(&repository, target).unwrap();
            move_branch(&repository, &prepared.branch, target).unwrap();
        }
    }
    dir
}

fn assert_repaired_by_the_next_sync(dir: &Path) {
    let a = dir.join("a");
    let todo = a.join("sub/todo.txt");
    let result = check(&todo, None, true);
    assert!(
        matches!(
            result,
            Ok(Checked::Sync {
                state: State::Clean,
                ..
            })
        ),
        "{result:?}"
    );
    assert_eq!(std::fs::read_to_string(&todo).unwrap(), MERGED);
    Vcs::Git.sync(&todo).unwrap();
    assert_eq!(
        git(&dir.join("remote"), &["show", "HEAD:sub/todo.txt"]),
        MERGED.trim()
    );
    assert!(!a.join(".git/rtm-sync").exists());
}

#[test]
fn a_record_alone_is_finished() {
    assert_repaired_by_the_next_sync(&stopped_sync("record", Stop::Record));
}

#[test]
fn an_emptied_file_is_restored() {
    assert_repaired_by_the_next_sync(&stopped_sync("emptied", Stop::Emptied));
}

#[test]
fn a_half_written_file_is_completed() {
    assert_repaired_by_the_next_sync(&stopped_sync("half", Stop::HalfWritten));
}

#[test]
fn a_removed_file_is_restored() {
    assert_repaired_by_the_next_sync(&stopped_sync("removed", Stop::Removed));
}

#[test]
fn written_files_with_the_branch_not_moved_are_finished() {
    assert_repaired_by_the_next_sync(&stopped_sync("written", Stop::FilesWritten));
}

#[test]
fn a_moved_branch_with_the_record_left_is_finished() {
    assert_repaired_by_the_next_sync(&stopped_sync("moved", Stop::BranchMoved));
}

#[test]
fn a_record_that_does_not_fit_the_branch_fails_and_changes_nothing() {
    let dir = diverged("misfit");
    let a = dir.join("a");
    let todo = a.join("sub/todo.txt");
    let repository = Repository::open(&a).unwrap();
    let prepared = prepare(&repository).unwrap();
    // Its old commit is not the branch's, and neither is its new one.
    write_record(&repository, prepared.upstream, prepared.target.unwrap()).unwrap();
    drop(repository);
    let (head, content) = (
        git(&a, &["rev-parse", "HEAD"]),
        std::fs::read(&todo).unwrap(),
    );

    let result = Vcs::Git.state(&todo);
    assert!(matches!(result, Err(Error::Failed(_))), "{result:?}");
    assert_eq!(git(&a, &["rev-parse", "HEAD"]), head);
    assert_eq!(std::fs::read(&todo).unwrap(), content);
    assert!(a.join(".git/rtm-sync").exists());
}

#[test]
fn a_record_between_equal_trees_leaves_other_files_alone() {
    // Both clones made the same change, so the sync moves the branch and no file changes.
    let dir = clones("equal");
    let (a, b) = (dir.join("a"), dir.join("b"));
    std::fs::write(b.join("sub/todo.txt"), "one\ntwo\n").unwrap();
    git(&b, &["commit", "--quiet", "-am", "by hand"]);
    git(&b, &["push", "--quiet"]);
    std::fs::write(a.join("sub/todo.txt"), "one\ntwo\n").unwrap();
    let change = Change::Add("two".parse().unwrap());
    Vcs::Git.commit(&a.join("sub/todo.txt"), &change).unwrap();
    let repository = Repository::open(&a).unwrap();
    let prepared = prepare(&repository).unwrap();
    write_record(&repository, prepared.local, prepared.target.unwrap()).unwrap();
    drop(repository);
    std::fs::write(a.join("other.txt"), "mine\n").unwrap();

    Vcs::Git.state(&a.join("sub/todo.txt")).unwrap();
    assert_eq!(
        std::fs::read_to_string(a.join("other.txt")).unwrap(),
        "mine\n"
    );
    assert!(!a.join(".git/rtm-sync").exists());
    assert_eq!(
        git(&a, &["rev-parse", "HEAD"]),
        git(&b, &["rev-parse", "HEAD"])
    );
}

#[test]
fn a_sync_into_an_unborn_branch_is_finished_after_a_stop() {
    let dir = std::env::temp_dir().join(format!("rtmsync interrupt {} unborn", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("no hooks")).unwrap();
    git(&dir, &["init", "--quiet", "--bare", "remote"]);
    isolate(&dir.join("remote"), &dir);
    let (remote, c) = (dir.join("remote"), dir.join("c"));
    let identity = crate::Identity {
        name: "rtm test".into(),
        email: "rtm@example.com".into(),
    };
    clone(remote.to_str().unwrap(), &c, Some(&identity)).unwrap();
    isolate(&c, &dir);

    // Another clone gives the remote its first commit.
    let hooks = format!("core.hooksPath={}", dir.join("no hooks").to_str().unwrap());
    git(&dir, &["clone", "--quiet", "-c", &hooks, "remote", "o"]);
    let o = dir.join("o");
    isolate(&o, &dir);
    std::fs::create_dir(o.join("sub")).unwrap();
    std::fs::write(o.join("sub/todo.txt"), "one\ntwo\n").unwrap();
    git(&o, &["add", "sub/todo.txt"]);
    git(&o, &["commit", "--quiet", "-m", "first"]);
    // `git` and libgit2 may name a first branch differently; the push uses the clone `c`'s name.
    let branch = git(&c, &["symbolic-ref", "--short", "HEAD"]);
    git(
        &o,
        &[
            "push",
            "--quiet",
            "origin",
            &format!("HEAD:refs/heads/{branch}"),
        ],
    );

    let repository = Repository::open(&c).unwrap();
    let prepared = prepare(&repository).unwrap();
    assert_eq!(prepared.local, None);
    let target = prepared.target.unwrap();
    write_record(&repository, prepared.local, target).unwrap();
    drop(repository);
    let todo = c.join("sub/todo.txt");
    std::fs::create_dir(c.join("sub")).unwrap();
    std::fs::write(&todo, "one").unwrap();

    Vcs::Git.state(&todo).unwrap();
    assert_eq!(std::fs::read_to_string(&todo).unwrap(), "one\ntwo\n");
    assert_eq!(git(&c, &["rev-parse", "HEAD"]), target.to_string());
    assert_eq!(git(&c, &["status", "--porcelain"]), "");
    assert!(!c.join(".git/rtm-sync").exists());
}

#[test]
fn a_reset_stopped_after_its_record_is_finished() {
    // `a` has a commit of its own that the remote's does not contain; the reset drops it.
    let dir = diverged("reset");
    let a = dir.join("a");
    let todo = a.join("sub/todo.txt");
    let repository = Repository::open(&a).unwrap();
    let prepared = prepare(&repository).unwrap();
    let upstream = prepared.upstream.unwrap();
    write_record(&repository, prepared.local, upstream).unwrap();
    drop(repository);

    Vcs::Git.state(&todo).unwrap();
    assert_eq!(std::fs::read_to_string(&todo).unwrap(), "one\ntwo\n");
    assert_eq!(git(&a, &["rev-parse", "HEAD"]), upstream.to_string());
    assert_eq!(git(&a, &["status", "--porcelain"]), "");
    assert!(!a.join(".git/rtm-sync").exists());
}
