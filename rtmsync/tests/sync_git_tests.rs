use std::path::{Path, PathBuf};
use std::process::Command;

use rstest::rstest;
use rtmsync::{Change, Checked, Error, Identity, Refusal, State, Vcs, check};
use todotxt::TodoItem;

fn item(text: &str) -> TodoItem {
    text.parse().unwrap()
}

fn add(text: &str) -> Change {
    Change::Add(item(text))
}

fn removal(file: &Path) -> Change {
    Change::Remove(file.to_path_buf())
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn scratch(name: &str) -> PathBuf {
    // Its own directory per call: the cases of one test run side by side.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("rtmsync git test {pid} {call} {name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("no hooks")).unwrap();
    dir
}

/// Local config that keeps the user's global identity, signing, hooks, rerere and line-ending
/// conversion out of the tests.
/// `scratch` is the directory holding the empty `no hooks` directory.
fn isolate(repo: &Path, scratch: &Path) {
    let hooks = scratch.join("no hooks");
    git(repo, &["config", "user.name", "rtm test"]);
    git(repo, &["config", "user.email", "rtm@example.com"]);
    git(repo, &["config", "commit.gpgsign", "false"]);
    git(repo, &["config", "core.hooksPath", hooks.to_str().unwrap()]);
    git(repo, &["config", "rerere.enabled", "false"]);
    git(repo, &["config", "core.autocrlf", "false"]);
}

/// A scratch git repository holding an empty, untracked `sub/todo.txt`.
fn repo(name: &str) -> PathBuf {
    let dir = scratch(name);
    std::fs::create_dir(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/todo.txt"), "").unwrap();
    git(&dir, &["init", "--quiet"]);
    isolate(&dir, &dir);
    dir
}

/// A scratch bare `remote` and two clones of it, `a` and `b`, sharing a committed and pushed
/// `sub/todo.txt` holding "one". Returns the scratch directory.
fn remote_and_clones(name: &str) -> PathBuf {
    let dir = scratch(name);
    git(&dir, &["init", "--quiet", "--bare", "remote"]);
    isolate(&dir.join("remote"), &dir);
    let hooks = format!("core.hooksPath={}", dir.join("no hooks").to_str().unwrap());
    for clone in ["a", "b"] {
        git(&dir, &["clone", "--quiet", "-c", &hooks, "remote", clone]);
        isolate(&dir.join(clone), &dir);
        if clone == "a" {
            std::fs::create_dir(dir.join("a/sub")).unwrap();
            std::fs::write(dir.join("a/sub/todo.txt"), "one\n").unwrap();
            Vcs::Git
                .commit(&dir.join("a/sub/todo.txt"), &add("one"))
                .unwrap();
            git(&dir.join("a"), &["push", "--quiet", "-u", "origin", "HEAD"]);
        }
    }
    dir
}

#[test]
fn an_untracked_file_is_added_and_committed() {
    let dir = repo("untracked");
    Vcs::Git
        .commit(&dir.join("sub/todo.txt"), &add("Buy milk"))
        .unwrap();
    assert_eq!(
        git(&dir, &["log", "-1", "--format=%s"]),
        "rtm: add Buy milk"
    );
    assert_eq!(
        git(&dir, &["show", "--name-only", "--format=", "HEAD"]),
        "sub/todo.txt"
    );
}

#[test]
fn only_the_file_is_committed() {
    let dir = repo("only");
    Vcs::Git
        .commit(&dir.join("sub/todo.txt"), &add("first"))
        .unwrap();
    std::fs::write(dir.join("other.txt"), "staged\n").unwrap();
    git(&dir, &["add", "other.txt"]);
    std::fs::write(dir.join("sub/todo.txt"), "Buy milk\n").unwrap();
    Vcs::Git
        .commit(&dir.join("sub/todo.txt"), &add("second"))
        .unwrap();
    assert_eq!(
        git(&dir, &["show", "--name-only", "--format=", "HEAD"]),
        "sub/todo.txt"
    );
    assert_eq!(git(&dir, &["diff", "--cached", "--name-only"]), "other.txt");
}

#[test]
fn an_unchanged_file_commits_nothing() {
    let dir = repo("unchanged");
    Vcs::Git
        .commit(&dir.join("sub/todo.txt"), &add("first"))
        .unwrap();
    Vcs::Git
        .commit(&dir.join("sub/todo.txt"), &add("second"))
        .unwrap();
    assert_eq!(git(&dir, &["rev-list", "--count", "HEAD"]), "1");
}

#[test]
fn two_files_are_committed_together() {
    let dir = repo("two files");
    let (todo, done) = (dir.join("sub/todo.txt"), dir.join("sub/done.txt"));
    Vcs::Git.commit(&todo, &add("first")).unwrap();
    std::fs::write(dir.join("other.txt"), "staged\n").unwrap();
    git(&dir, &["add", "other.txt"]);
    std::fs::write(&todo, "Open\n").unwrap();
    std::fs::write(&done, "x Done\n").unwrap();
    Vcs::Git
        .commit_files(&[&todo, &done], &Change::Archive(vec![item("x Done")]))
        .unwrap();
    assert_eq!(
        git(&dir, &["log", "-1", "--format=%s"]),
        "rtm: archive Done"
    );
    assert_eq!(
        git(&dir, &["show", "--name-only", "--format=", "HEAD"]),
        "sub/done.txt\nsub/todo.txt"
    );
    assert_eq!(git(&dir, &["diff", "--cached", "--name-only"]), "other.txt");
}

#[test]
fn an_ignored_file_is_left_out() {
    let dir = repo("ignored archive");
    let (todo, done) = (dir.join("sub/todo.txt"), dir.join("sub/done.txt"));
    std::fs::write(dir.join(".gitignore"), "done.txt\n").unwrap();
    std::fs::write(&done, "x Done\n").unwrap();
    Vcs::Git
        .commit_files(&[&todo, &done], &Change::Archive(vec![item("x Done")]))
        .unwrap();
    assert_eq!(
        git(&dir, &["show", "--name-only", "--format=", "HEAD"]),
        "sub/todo.txt"
    );
    assert_eq!(Vcs::Git.state(&done).unwrap(), State::Ignored);
}

#[test]
fn unchanged_files_commit_nothing() {
    let dir = repo("unchanged files");
    let (todo, done) = (dir.join("sub/todo.txt"), dir.join("sub/done.txt"));
    std::fs::write(&done, "x Done\n").unwrap();
    Vcs::Git
        .commit_files(&[&todo, &done], &add("first"))
        .unwrap();
    Vcs::Git
        .commit_files(&[&todo, &done], &add("second"))
        .unwrap();
    assert_eq!(git(&dir, &["rev-list", "--count", "HEAD"]), "1");
}

#[test]
fn sync_pushes_a_local_commit() {
    let dir = remote_and_clones("push");
    std::fs::write(dir.join("a/sub/todo.txt"), "one\ntwo\n").unwrap();
    Vcs::Git
        .commit(&dir.join("a/sub/todo.txt"), &add("two"))
        .unwrap();
    Vcs::Git.sync(&dir.join("a/sub/todo.txt")).unwrap();
    assert_eq!(
        git(&dir.join("remote"), &["log", "-1", "--format=%s"]),
        "rtm: add two"
    );
}

#[test]
fn sync_rebases_local_commits_onto_the_remote() {
    let dir = remote_and_clones("rebase");
    std::fs::write(dir.join("b/other.txt"), "other\n").unwrap();
    git(&dir.join("b"), &["add", "other.txt"]);
    git(&dir.join("b"), &["commit", "--quiet", "-m", "other"]);
    git(&dir.join("b"), &["push", "--quiet"]);
    std::fs::write(dir.join("a/sub/todo.txt"), "one\ntwo\n").unwrap();
    Vcs::Git
        .commit(&dir.join("a/sub/todo.txt"), &add("two"))
        .unwrap();
    Vcs::Git.sync(&dir.join("a/sub/todo.txt")).unwrap();
    assert_eq!(
        git(&dir.join("remote"), &["log", "-3", "--format=%s"]),
        "rtm: add two\nother\nrtm: add one"
    );
}

#[test]
fn sync_with_nothing_to_do_succeeds() {
    let dir = remote_and_clones("nothing");
    Vcs::Git.sync(&dir.join("a/sub/todo.txt")).unwrap();
}

#[test]
#[cfg(not(feature = "linked"))]
fn sync_stops_on_a_conflict_and_leaves_it_to_the_user() {
    let dir = remote_and_clones("conflict");
    git(&dir.join("b"), &["pull", "--quiet"]);
    std::fs::write(dir.join("b/sub/todo.txt"), "one\nfrom b\n").unwrap();
    Vcs::Git
        .commit(&dir.join("b/sub/todo.txt"), &add("b"))
        .unwrap();
    git(&dir.join("b"), &["push", "--quiet"]);
    std::fs::write(dir.join("a/sub/todo.txt"), "one\nfrom a\n").unwrap();
    Vcs::Git
        .commit(&dir.join("a/sub/todo.txt"), &add("a"))
        .unwrap();
    let result = Vcs::Git.sync(&dir.join("a/sub/todo.txt"));
    assert!(matches!(result, Err(Error::Conflict)), "{result:?}");
    // The stopped rebase stays for the user, and nothing was pushed.
    assert!(dir.join("a/.git/rebase-merge").exists());
    assert_eq!(
        git(&dir.join("remote"), &["log", "-1", "--format=%s"]),
        "rtm: add b"
    );
}

#[test]
fn sync_without_an_upstream_fails() {
    let dir = repo("no upstream");
    Vcs::Git
        .commit(&dir.join("sub/todo.txt"), &add("first"))
        .unwrap();
    let result = Vcs::Git.sync(&dir.join("sub/todo.txt"));
    assert!(matches!(result, Err(Error::Failed { .. })), "{result:?}");
}

#[test]
fn sync_treats_a_resolved_but_unfinished_rebase_as_a_conflict() {
    let dir = stopped_rebase("unfinished");
    // A detached HEAD has no upstream, so callers must not rely on has_remote to reach sync.
    assert!(Vcs::Git.is_conflicted(&dir.join("a/sub/todo.txt")).unwrap());
    let result = Vcs::Git.sync(&dir.join("a/sub/todo.txt"));
    assert!(matches!(result, Err(Error::Conflict)), "{result:?}");
    assert_eq!(
        git(&dir.join("remote"), &["log", "-1", "--format=%s"]),
        "rtm: add b"
    );
}

#[test]
fn sync_accepts_the_same_change_made_in_both_clones() {
    let dir = remote_and_clones("same change");
    git(&dir.join("b"), &["pull", "--quiet"]);
    std::fs::write(dir.join("b/sub/todo.txt"), "one\ntwo\n").unwrap();
    git(&dir.join("b"), &["add", "sub/todo.txt"]);
    git(&dir.join("b"), &["commit", "--quiet", "-m", "by hand"]);
    git(&dir.join("b"), &["push", "--quiet"]);
    std::fs::write(dir.join("a/sub/todo.txt"), "one\ntwo\n").unwrap();
    Vcs::Git
        .commit(&dir.join("a/sub/todo.txt"), &add("two"))
        .unwrap();
    Vcs::Git.sync(&dir.join("a/sub/todo.txt")).unwrap();
    assert_eq!(
        git(&dir.join("remote"), &["log", "--format=%s"]),
        "by hand\nrtm: add one"
    );
    assert_eq!(
        git(&dir.join("a"), &["show", "HEAD:sub/todo.txt"]),
        "one\ntwo"
    );
}

#[test]
fn an_uncommitted_change_to_another_file_survives_a_sync() {
    let dir = remote_and_clones("uncommitted");
    std::fs::write(dir.join("b/other.txt"), "other\n").unwrap();
    git(&dir.join("b"), &["add", "other.txt"]);
    git(&dir.join("b"), &["commit", "--quiet", "-m", "other"]);
    git(&dir.join("b"), &["push", "--quiet"]);
    let todo = dir.join("a/sub/todo.txt");
    std::fs::write(&todo, "one\nby hand\n").unwrap();
    Vcs::Git.sync(&todo).unwrap();
    assert!(dir.join("a/other.txt").exists());
    assert_eq!(std::fs::read_to_string(&todo).unwrap(), "one\nby hand\n");
    assert_eq!(Vcs::Git.state(&todo).unwrap(), State::Modified);
}

/// The clones of `remote_and_clones` after `b` pushed a change to `sub/todo.txt` and `a` committed
/// a different one to it, so that `a` has a conflict to find.
fn conflicting_clones(name: &str) -> PathBuf {
    let dir = remote_and_clones(name);
    git(&dir.join("b"), &["pull", "--quiet"]);
    std::fs::write(dir.join("b/sub/todo.txt"), "one\nfrom b\n").unwrap();
    Vcs::Git
        .commit(&dir.join("b/sub/todo.txt"), &add("b"))
        .unwrap();
    git(&dir.join("b"), &["push", "--quiet"]);
    std::fs::write(dir.join("a/sub/todo.txt"), "one\nfrom a\n").unwrap();
    Vcs::Git
        .commit(&dir.join("a/sub/todo.txt"), &add("a"))
        .unwrap();
    dir
}

#[test]
#[cfg(feature = "linked")]
fn a_conflict_leaves_the_clone_as_it_was() {
    let dir = conflicting_clones("linked conflict");
    let a = dir.join("a");
    let todo = a.join("sub/todo.txt");
    let before = (
        git(&a, &["rev-parse", "HEAD"]),
        std::fs::read(a.join(".git/index")).unwrap(),
        std::fs::read(&todo).unwrap(),
        git(&a, &["status", "--porcelain=v2"]),
    );
    let result = Vcs::Git.sync(&todo);
    assert!(matches!(result, Err(Error::Conflict)), "{result:?}");
    let after = (
        git(&a, &["rev-parse", "HEAD"]),
        std::fs::read(a.join(".git/index")).unwrap(),
        std::fs::read(&todo).unwrap(),
        git(&a, &["status", "--porcelain=v2"]),
    );
    assert_eq!(before, after);
    assert!(!a.join(".git/rebase-merge").exists());
    assert!(!a.join(".git/rebase-apply").exists());
    assert!(!a.join(".git/rtm-sync").exists());
    assert_eq!(
        git(&dir.join("remote"), &["log", "-1", "--format=%s"]),
        "rtm: add b"
    );
}

#[test]
#[cfg(feature = "linked")]
fn an_uncommitted_change_in_the_way_fails_the_sync() {
    let dir = remote_and_clones("linked in the way");
    git(&dir.join("b"), &["pull", "--quiet"]);
    std::fs::write(dir.join("b/sub/todo.txt"), "one\nfrom b\n").unwrap();
    Vcs::Git
        .commit(&dir.join("b/sub/todo.txt"), &add("b"))
        .unwrap();
    git(&dir.join("b"), &["push", "--quiet"]);
    let a = dir.join("a");
    let todo = a.join("sub/todo.txt");
    std::fs::write(&todo, "one\nby hand\n").unwrap();
    let head = git(&a, &["rev-parse", "HEAD"]);
    let result = Vcs::Git.sync(&todo);
    assert!(matches!(result, Err(Error::Failed { .. })), "{result:?}");
    assert_eq!(git(&a, &["rev-parse", "HEAD"]), head);
    assert!(!a.join(".git/rtm-sync").exists());
    assert_eq!(std::fs::read_to_string(&todo).unwrap(), "one\nby hand\n");
    assert_eq!(Vcs::Git.state(&todo).unwrap(), State::Modified);
}

#[test]
fn a_file_is_tracked_once_committed() {
    let dir = repo("tracked");
    assert!(!Vcs::Git.is_conflicted(&dir.join("sub/todo.txt")).unwrap());
    assert!(!Vcs::Git.is_tracked(&dir.join("sub/todo.txt")).unwrap());
    Vcs::Git
        .commit(&dir.join("sub/todo.txt"), &add("first"))
        .unwrap();
    assert!(Vcs::Git.is_tracked(&dir.join("sub/todo.txt")).unwrap());
}

#[cfg(unix)]
#[test]
fn a_missing_tracked_file_is_found_through_a_symlinked_directory() {
    let dir = repo("symlinked");
    let todo = dir.join("sub/todo.txt");
    Vcs::Git.commit(&todo, &add("one")).unwrap();
    std::fs::remove_file(&todo).unwrap();
    let link = dir.join("link");
    std::os::unix::fs::symlink(&dir, &link).unwrap();
    let through = link.join("sub/todo.txt");
    assert!(Vcs::Git.is_tracked(&through).unwrap());
    let result = check(&through, None, true);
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
}

#[test]
#[cfg(feature = "linked")]
fn leftover_lock_files_are_removed() {
    let dir = repo("leftover locks");
    let todo = dir.join("sub/todo.txt");
    Vcs::Git.commit(&todo, &add("first")).unwrap();
    std::fs::write(&todo, "Buy milk\n").unwrap();
    let branch = git(&dir, &["branch", "--show-current"]);
    let locks = [
        dir.join(".git/index.lock"),
        dir.join(format!(".git/refs/heads/{branch}.lock")),
    ];
    for lock in &locks {
        std::fs::write(lock, "").unwrap();
    }
    Vcs::Git.commit(&todo, &add("second")).unwrap();
    assert_eq!(git(&dir, &["log", "-1", "--format=%s"]), "rtm: add second");
    for lock in &locks {
        assert!(!lock.exists(), "{lock:?}");
    }
}

#[test]
fn only_a_clone_with_an_upstream_has_a_remote() {
    let plain = repo("no remote");
    Vcs::Git
        .commit(&plain.join("sub/todo.txt"), &add("first"))
        .unwrap();
    assert!(!Vcs::Git.has_remote(&plain.join("sub/todo.txt")).unwrap());
    let dir = remote_and_clones("remote");
    assert!(Vcs::Git.has_remote(&dir.join("a/sub/todo.txt")).unwrap());
}

#[test]
#[cfg(not(feature = "linked"))]
fn commit_waits_out_a_briefly_held_index_lock() {
    let dir = repo("short lock");
    Vcs::Git
        .commit(&dir.join("sub/todo.txt"), &add("first"))
        .unwrap();
    std::fs::write(dir.join("sub/todo.txt"), "Buy milk\n").unwrap();
    // Another git process, such as rtmcli, holding the index for a moment.
    let lock = dir.join(".git/index.lock");
    std::fs::write(&lock, "").unwrap();
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::remove_file(lock).unwrap();
    });
    Vcs::Git
        .commit(&dir.join("sub/todo.txt"), &add("second"))
        .unwrap();
    releaser.join().unwrap();
    assert_eq!(git(&dir, &["log", "-1", "--format=%s"]), "rtm: add second");
}

#[test]
#[cfg(not(feature = "linked"))]
fn commit_gives_up_on_an_index_lock_that_stays() {
    let dir = repo("held lock");
    let lock = dir.join(".git/index.lock");
    std::fs::write(&lock, "").unwrap();
    let result = Vcs::Git.commit(&dir.join("sub/todo.txt"), &add("first"));
    assert!(matches!(result, Err(Error::Failed { .. })), "{result:?}");
    // rtm never removes another process's lock.
    assert!(lock.exists());
}

#[test]
fn state_tells_untracked_clean_and_modified() {
    let dir = repo("state");
    let todo = dir.join("sub/todo.txt");
    assert_eq!(Vcs::Git.state(&todo).unwrap(), State::Untracked);

    git(&dir, &["add", "sub/todo.txt"]);
    assert_eq!(
        Vcs::Git.state(&todo).unwrap(),
        State::Modified,
        "added, never committed"
    );
    Vcs::Git.commit(&todo, &add("one")).unwrap();
    assert_eq!(Vcs::Git.state(&todo).unwrap(), State::Clean);

    // Another dirty file leaves the todo.txt clean.
    std::fs::write(dir.join("other.txt"), "other\n").unwrap();
    git(&dir, &["add", "other.txt"]);
    assert_eq!(Vcs::Git.state(&todo).unwrap(), State::Clean);

    std::fs::write(&todo, "one\n").unwrap();
    assert_eq!(Vcs::Git.state(&todo).unwrap(), State::Modified, "unstaged");
    git(&dir, &["add", "sub/todo.txt"]);
    assert_eq!(Vcs::Git.state(&todo).unwrap(), State::Modified, "staged");
    std::fs::write(&todo, "one\ntwo\n").unwrap();
    assert_eq!(
        Vcs::Git.state(&todo).unwrap(),
        State::Modified,
        "partly staged"
    );
}

#[test]
fn state_tells_a_file_ignored_by_name_or_by_its_directory() {
    let dir = repo("ignored");
    let todo = dir.join("sub/todo.txt");
    std::fs::write(dir.join(".gitignore"), "todo.txt\n").unwrap();
    assert_eq!(Vcs::Git.state(&todo).unwrap(), State::Ignored);
    std::fs::write(dir.join(".gitignore"), "sub/\n").unwrap();
    assert_eq!(Vcs::Git.state(&todo).unwrap(), State::Ignored);
}

/// Clone `a` of `remote_and_clones`, stopped in a rebase whose conflict in `sub/todo.txt` the user
/// resolved and staged without running `git rebase --continue`. The `git` program stops the rebase,
/// so that the tests built on this show that every backend sees a rebase it stopped. Returns the
/// scratch directory.
fn stopped_rebase(name: &str) -> PathBuf {
    let dir = remote_and_clones(name);
    git(&dir.join("b"), &["pull", "--quiet"]);
    std::fs::write(dir.join("b/sub/todo.txt"), "one\nfrom b\n").unwrap();
    Vcs::Git
        .commit(&dir.join("b/sub/todo.txt"), &add("b"))
        .unwrap();
    git(&dir.join("b"), &["push", "--quiet"]);
    std::fs::write(dir.join("a/sub/todo.txt"), "one\nfrom a\n").unwrap();
    Vcs::Git
        .commit(&dir.join("a/sub/todo.txt"), &add("a"))
        .unwrap();
    let pull = Command::new("git")
        .current_dir(dir.join("a"))
        .args(["pull", "--quiet", "--rebase"])
        .output()
        .unwrap();
    assert!(!pull.status.success(), "{pull:?}");
    assert!(dir.join("a/.git/rebase-merge").exists());
    std::fs::write(dir.join("a/sub/todo.txt"), "one\nfrom b\nfrom a\n").unwrap();
    git(&dir.join("a"), &["add", "sub/todo.txt"]);
    dir
}

#[test]
fn check_leaves_a_file_outside_a_repository_unsynced() {
    let dir = scratch("check none");
    let todo = dir.join("todo.txt");
    std::fs::write(&todo, "").unwrap();
    let result = check(&todo, None, true);
    assert!(matches!(result, Ok(Checked::NotVersioned)), "{result:?}");
}

#[test]
fn check_leaves_an_ignored_file_unsynced() {
    let dir = repo("check ignored");
    std::fs::write(dir.join(".gitignore"), "todo.txt\n").unwrap();
    let result = check(&dir.join("sub/todo.txt"), None, true);
    assert!(matches!(result, Ok(Checked::NotVersioned)), "{result:?}");
}

#[test]
fn check_syncs_an_untracked_file_only_when_the_caller_adds_it() {
    let dir = repo("check untracked");
    let todo = dir.join("sub/todo.txt");
    let result = check(&todo, None, false);
    assert!(
        matches!(result, Ok(Checked::Untracked(Vcs::Git))),
        "{result:?}"
    );
    let result = check(&todo, None, true);
    assert!(
        matches!(
            result,
            Ok(Checked::Sync {
                vcs: Vcs::Git,
                state: State::Untracked,
                remote: false
            })
        ),
        "{result:?}"
    );
}

#[test]
fn check_syncs_a_missing_file_only_when_it_is_tracked() {
    let dir = repo("check missing");
    let result = check(&dir.join("sub/never.txt"), None, true);
    assert!(matches!(result, Ok(Checked::NotVersioned)), "{result:?}");
    let todo = dir.join("sub/todo.txt");
    Vcs::Git.commit(&todo, &add("one")).unwrap();
    std::fs::remove_file(&todo).unwrap();
    // Not `Modified`: committing the deletion would remove every item.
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
}

#[test]
fn check_refuses_outside_changes_unless_the_caller_commits_them() {
    let dir = repo("check modified");
    let todo = dir.join("sub/todo.txt");
    Vcs::Git.commit(&todo, &add("one")).unwrap();
    let result = check(&todo, None, false);
    assert!(
        matches!(
            result,
            Ok(Checked::Sync {
                vcs: Vcs::Git,
                state: State::Clean,
                remote: false
            })
        ),
        "{result:?}"
    );
    std::fs::write(&todo, "by hand\n").unwrap();
    assert_eq!(check(&todo, None, false).unwrap_err(), Refusal::Modified);
    let result = check(&todo, None, true);
    assert!(
        matches!(
            result,
            Ok(Checked::Sync {
                state: State::Modified,
                ..
            })
        ),
        "{result:?}"
    );
}

#[test]
fn check_finds_the_remote_of_a_clone() {
    let dir = remote_and_clones("check remote");
    let result = check(&dir.join("a/sub/todo.txt"), None, false);
    assert!(
        matches!(
            result,
            Ok(Checked::Sync {
                vcs: Vcs::Git,
                state: State::Clean,
                remote: true
            })
        ),
        "{result:?}"
    );
}

#[rstest]
fn check_finds_a_conflict_before_outside_changes(#[values(false, true)] commit_changes: bool) {
    let dir = stopped_rebase("check conflict");
    let todo = dir.join("a/sub/todo.txt");
    assert_eq!(Vcs::Git.state(&todo).unwrap(), State::Modified);
    assert_eq!(
        check(&todo, None, commit_changes).unwrap_err(),
        Refusal::Conflicted(State::Modified),
        "commit_changes: {commit_changes}"
    );
}

#[test]
fn check_tells_an_untracked_file_in_a_conflicted_repository() {
    let dir = stopped_rebase("check conflict untracked");
    let new = dir.join("a/sub/new.txt");
    std::fs::write(&new, "").unwrap();
    let result = check(&new, None, false);
    assert!(
        matches!(result, Ok(Checked::Untracked(Vcs::Git))),
        "{result:?}"
    );
    assert_eq!(
        check(&new, None, true).unwrap_err(),
        Refusal::Conflicted(State::Untracked)
    );
}

#[test]
fn check_needs_a_choice_the_directory_has() {
    let dir = repo("check choice");
    let todo = dir.join("sub/todo.txt");
    Vcs::Git.commit(&todo, &add("one")).unwrap();
    assert_eq!(
        check(&todo, Some(Vcs::Pijul), false).unwrap_err(),
        Refusal::NotChosen {
            found: Vcs::Git,
            chosen: Vcs::Pijul
        }
    );
    // Detection looks at markers only, so an empty `.pijul` makes the directory ambiguous.
    std::fs::create_dir(dir.join(".pijul")).unwrap();
    assert_eq!(
        check(&todo, None, false).unwrap_err(),
        Refusal::Ambiguous(vec![Vcs::Git, Vcs::Pijul])
    );
    let result = check(&todo, Some(Vcs::Git), false);
    assert!(
        matches!(
            result,
            Ok(Checked::Sync {
                vcs: Vcs::Git,
                state: State::Clean,
                ..
            })
        ),
        "{result:?}"
    );
}

#[test]
fn check_does_not_refuse_a_file_when_a_check_fails() {
    let dir = scratch("check broken");
    std::fs::create_dir(dir.join("sub")).unwrap();
    // Passes detection, which looks at markers only, but every git call fails.
    let gitdir = format!("gitdir: {}\n", dir.join("missing").display());
    std::fs::write(dir.join(".git"), gitdir).unwrap();
    let todo = dir.join("sub/todo.txt");
    std::fs::write(&todo, "").unwrap();
    let result = check(&todo, None, false);
    assert!(
        matches!(result, Ok(Checked::Unavailable(Error::Failed { .. }))),
        "{result:?}"
    );
}

#[test]
#[cfg(not(feature = "linked"))]
fn an_operation_that_cannot_start_git_says_so() {
    let dir = scratch("cannot start");
    // Starting any program in a directory that does not exist fails.
    let result = Vcs::Git.is_tracked(&dir.join("missing/todo.txt"));
    let error = result.unwrap_err();
    assert_eq!(error.to_string(), "cannot run git");
    let source = std::error::Error::source(&error).expect("a source");
    assert!(
        source.downcast_ref::<std::io::Error>().is_some(),
        "{source:?}"
    );
}

#[test]
#[cfg(not(feature = "linked"))]
fn an_operation_that_fails_prints_git_status_and_stderr() {
    let dir = scratch("failed message");
    std::fs::create_dir(dir.join("sub")).unwrap();
    let gitdir = format!("gitdir: {}\n", dir.join("missing").display());
    std::fs::write(dir.join(".git"), gitdir).unwrap();
    let todo = dir.join("sub/todo.txt");
    std::fs::write(&todo, "").unwrap();
    // Built from a direct run: the status prints differently per system and git translates it.
    let direct = Command::new("git")
        .current_dir(dir.join("sub"))
        .args(["status", "--porcelain=v2"])
        .output()
        .unwrap();
    assert!(!direct.status.success());
    let stderr = String::from_utf8_lossy(&direct.stderr);
    let expected = format!("git failed ({}): {}", direct.status, stderr.trim());
    let error = Vcs::Git.is_conflicted(&todo).unwrap_err();
    assert!(matches!(error, Error::Failed { .. }), "{error:?}");
    assert_eq!(error.to_string(), expected);
}

fn identity() -> Identity {
    Identity {
        name: "Phone User".into(),
        email: "phone@example.com".into(),
    }
}

/// What `isolate` does, without overwriting the identity that `clone` wrote.
#[cfg(feature = "linked")]
fn harden(clone: &Path, scratch: &Path) {
    let hooks = scratch.join("no hooks");
    git(clone, &["config", "commit.gpgsign", "false"]);
    git(
        clone,
        &["config", "core.hooksPath", hooks.to_str().unwrap()],
    );
    git(clone, &["config", "rerere.enabled", "false"]);
}

#[test]
#[cfg(feature = "linked")]
fn a_clone_holds_the_remotes_file_and_syncs_back() {
    let dir = remote_and_clones("clone");
    let remote = dir.join("remote");
    let clone = dir.join("c");
    rtmsync::clone(remote.to_str().unwrap(), &clone, Some(&identity())).unwrap();
    let file = clone.join("sub/todo.txt");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\n");
    assert_eq!(
        git(&clone, &["config", "--local", "user.name"]),
        "Phone User"
    );
    assert_eq!(
        git(&clone, &["config", "--local", "user.email"]),
        "phone@example.com"
    );
    assert!(Vcs::Git.has_remote(&file).unwrap());
    harden(&clone, &dir);

    std::fs::write(&file, "one\ntwo\n").unwrap();
    Vcs::Git.commit(&file, &add("two")).unwrap();
    assert_eq!(
        git(&clone, &["log", "-1", "--format=%an <%ae>"]),
        "Phone User <phone@example.com>"
    );
    Vcs::Git.sync(&file).unwrap();
    assert_eq!(git(&remote, &["show", "HEAD:sub/todo.txt"]), "one\ntwo");
}

#[test]
#[cfg(feature = "linked")]
fn a_failed_clone_leaves_no_directory() {
    let dir = scratch("failed clone");
    let clone = dir.join("c");
    let missing = dir.join("no such remote");
    let result = rtmsync::clone(missing.to_str().unwrap(), &clone, Some(&identity()));
    assert!(matches!(result, Err(Error::Failed(_))), "{result:?}");
    assert!(!clone.exists());
}

#[test]
#[cfg(feature = "linked")]
fn a_clone_that_would_be_refused_creates_nothing() {
    let dir = remote_and_clones("refused clone");
    let remote = dir.join("remote");
    let remote = remote.to_str().unwrap();

    let existing = dir.join("existing");
    std::fs::create_dir(&existing).unwrap();
    assert!(rtmsync::clone(remote, &existing, Some(&identity())).is_err());
    assert_eq!(std::fs::read_dir(&existing).unwrap().count(), 0);

    let with_password = dir.join("with password");
    let address = "https://user:hunter2-secret@example.com/repo.git";
    let Err(e) = rtmsync::clone(address, &with_password, Some(&identity())) else {
        panic!("an address with a password is refused");
    };
    assert!(!e.to_string().contains("hunter2"), "{e}");
    assert!(!with_password.exists());
}

#[cfg(feature = "linked")]
#[rstest]
#[case::without_a_name("", "phone@example.com")]
#[case::without_an_email("Phone User", "")]
#[case::with_a_blank_name("  ", "phone@example.com")]
#[case::with_angle_brackets("Phone User <phone@example.com>", "phone@example.com")]
fn a_clone_without_a_full_identity_creates_nothing(#[case] name: &str, #[case] email: &str) {
    let dir = remote_and_clones("nameless clone");
    let remote = dir.join("remote");
    let nameless = dir.join("nameless");
    let identity = Identity {
        name: name.into(),
        email: email.into(),
    };
    assert!(rtmsync::clone(remote.to_str().unwrap(), &nameless, Some(&identity)).is_err());
    assert!(!nameless.exists());
}

/// A bare `remote` with no commit and a clone `c` of it made by `rtmsync::clone`.
#[cfg(feature = "linked")]
fn empty_remote_and_clone(name: &str) -> PathBuf {
    let dir = scratch(name);
    git(&dir, &["init", "--quiet", "--bare", "remote"]);
    isolate(&dir.join("remote"), &dir);
    let remote = dir.join("remote");
    rtmsync::clone(remote.to_str().unwrap(), &dir.join("c"), Some(&identity())).unwrap();
    harden(&dir.join("c"), &dir);
    dir
}

/// A clone `o` of the remote in `dir`, which commits `text` to `file` and pushes it to the branch
/// the clone `c` is on.
#[cfg(feature = "linked")]
fn push_from_another_clone(dir: &Path, file: &str, text: &str) {
    let hooks = format!("core.hooksPath={}", dir.join("no hooks").to_str().unwrap());
    git(dir, &["clone", "--quiet", "-c", &hooks, "remote", "o"]);
    let o = dir.join("o");
    isolate(&o, dir);
    std::fs::write(o.join(file), format!("{text}\n")).unwrap();
    Vcs::Git.commit(&o.join(file), &add(text)).unwrap();
    // `git` and libgit2 may name a first branch differently; the push uses the clone `c`'s name.
    let branch = git(&dir.join("c"), &["symbolic-ref", "--short", "HEAD"]);
    git(
        &o,
        &[
            "push",
            "--quiet",
            "origin",
            &format!("HEAD:refs/heads/{branch}"),
        ],
    );
}

#[test]
#[cfg(feature = "linked")]
fn a_clone_of_an_empty_remote_has_a_remote_and_creates_the_branch() {
    let dir = empty_remote_and_clone("empty remote");
    let (remote, clone) = (dir.join("remote"), dir.join("c"));
    let file = clone.join("todo.txt");
    assert!(Vcs::Git.has_remote(&file).unwrap());
    Vcs::Git.sync(&file).unwrap();
    assert_eq!(git(&remote, &["for-each-ref"]), "");

    std::fs::write(&file, "first\n").unwrap();
    Vcs::Git.commit(&file, &add("first")).unwrap();
    Vcs::Git.sync(&file).unwrap();
    // libgit2 names the branch, as `init.defaultBranch` and `master` decide for each machine.
    let branch = git(&clone, &["symbolic-ref", "--short", "HEAD"]);
    assert_eq!(
        git(&remote, &["show", &format!("{branch}:todo.txt")]),
        "first"
    );
    Vcs::Git.sync(&file).unwrap();
    assert!(!clone.join(".git/rtm-sync").exists());
}

#[test]
#[cfg(feature = "linked")]
fn an_empty_clone_syncs_to_a_remote_that_gained_commits() {
    let dir = empty_remote_and_clone("empty clone catches up");
    let clone = dir.join("c");
    push_from_another_clone(&dir, "todo.txt", "theirs");
    let file = clone.join("todo.txt");
    Vcs::Git.sync(&file).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "theirs\n");
    assert_eq!(git(&clone, &["status", "--porcelain"]), "");
    assert_eq!(
        git(&clone, &["rev-parse", "HEAD"]),
        git(&dir.join("o"), &["rev-parse", "HEAD"])
    );
    assert!(!clone.join(".git/rtm-sync").exists());
}

#[test]
#[cfg(feature = "linked")]
fn an_empty_clone_keeps_an_untracked_file_the_remote_also_has() {
    let dir = empty_remote_and_clone("empty clone in the way");
    let clone = dir.join("c");
    push_from_another_clone(&dir, "todo.txt", "theirs");
    let file = clone.join("todo.txt");
    std::fs::write(&file, "mine\n").unwrap();
    let result = Vcs::Git.sync(&file);
    assert!(matches!(result, Err(Error::Failed { .. })), "{result:?}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine\n");
    assert!(!clone.join(".git/rtm-sync").exists());
    assert_eq!(git(&clone, &["branch", "--list"]), "");
}

#[test]
#[cfg(feature = "linked")]
fn histories_with_no_common_commit_are_a_conflict() {
    let dir = empty_remote_and_clone("unrelated histories");
    let (remote, clone) = (dir.join("remote"), dir.join("c"));
    let file = clone.join("todo.txt");
    std::fs::write(&file, "mine\n").unwrap();
    Vcs::Git.commit(&file, &add("mine")).unwrap();
    push_from_another_clone(&dir, "other.txt", "theirs");
    let before = (
        git(&clone, &["rev-parse", "HEAD"]),
        std::fs::read(clone.join(".git/index")).unwrap(),
        std::fs::read(&file).unwrap(),
        git(&clone, &["status", "--porcelain=v2"]),
    );
    let result = Vcs::Git.sync(&file);
    assert!(matches!(result, Err(Error::Conflict)), "{result:?}");
    let after = (
        git(&clone, &["rev-parse", "HEAD"]),
        std::fs::read(clone.join(".git/index")).unwrap(),
        std::fs::read(&file).unwrap(),
        git(&clone, &["status", "--porcelain=v2"]),
    );
    assert_eq!(before, after);
    assert!(!clone.join(".git/rtm-sync").exists());
    let branch = git(&clone, &["symbolic-ref", "--short", "HEAD"]);
    assert_eq!(
        git(&remote, &["log", "-1", "--format=%s", &branch]),
        "rtm: add theirs"
    );
}

/// `conflicting_clones` with a second commit in `a` that adds `sub/archive.txt`, and a sync that
/// found the conflict, so that `a` holds the remote's commit as its upstream.
fn conflicted_clone(name: &str) -> PathBuf {
    let dir = conflicting_clones(name);
    let a = dir.join("a");
    std::fs::write(a.join("sub/archive.txt"), "done\n").unwrap();
    Vcs::Git
        .commit(&a.join("sub/archive.txt"), &add("archive"))
        .unwrap();
    let result = Vcs::Git.sync(&a.join("sub/todo.txt"));
    assert!(matches!(result, Err(Error::Conflict)), "{result:?}");
    dir
}

/// What an exit must leave alone when it fails.
#[cfg(feature = "linked")]
fn snapshot(clone: &Path) -> (String, Vec<u8>, Vec<u8>, String) {
    (
        git(clone, &["rev-parse", "HEAD"]),
        std::fs::read(clone.join(".git/index")).unwrap(),
        std::fs::read(clone.join("sub/todo.txt")).unwrap(),
        git(clone, &["status", "--porcelain=v2"]),
    )
}

/// The clone `a` of `dir` equals the remote's branch: same commit, same files, nothing pending.
fn assert_equals_the_remote(dir: &Path) {
    let a = dir.join("a");
    let branch = git(&a, &["symbolic-ref", "--short", "HEAD"]);
    assert_eq!(
        git(&a, &["rev-parse", "HEAD"]),
        git(&dir.join("remote"), &["rev-parse", &branch])
    );
    assert_eq!(
        std::fs::read_to_string(a.join("sub/todo.txt")).unwrap(),
        "one\nfrom b\n"
    );
    assert!(!a.join("sub/archive.txt").exists());
    assert_eq!(git(&a, &["status", "--porcelain"]), "");
    assert!(!a.join(".git/rtm-sync").exists());
}

#[test]
#[cfg(feature = "linked")]
fn set_aside_pushes_the_commits_and_resets_to_the_remote() {
    let dir = conflicted_clone("set aside");
    let (a, remote) = (dir.join("a"), dir.join("remote"));
    let todo = a.join("sub/todo.txt");
    let commits = git(&a, &["rev-parse", "HEAD"]);
    assert!(Vcs::Git.has_unpushed(&todo).unwrap());

    Vcs::Git.set_aside(&todo, "rtm-side").unwrap();
    assert_eq!(git(&remote, &["rev-parse", "rtm-side"]), commits);
    assert_equals_the_remote(&dir);
    assert!(!Vcs::Git.has_unpushed(&todo).unwrap());
    Vcs::Git.sync(&todo).unwrap();
}

#[test]
#[cfg(feature = "linked")]
fn set_aside_resets_nothing_when_the_side_branch_push_fails() {
    let dir = conflicted_clone("set aside refused");
    let (a, b) = (dir.join("a"), dir.join("b"));
    // The remote has the side branch at a commit that is not an ancestor of the clone's.
    git(
        &b,
        &["push", "--quiet", "origin", "HEAD:refs/heads/rtm-side"],
    );
    let before = snapshot(&a);
    let result = Vcs::Git.set_aside(&a.join("sub/todo.txt"), "rtm-side");
    assert!(matches!(result, Err(Error::Failed { .. })), "{result:?}");
    assert_eq!(snapshot(&a), before);
    assert!(a.join("sub/archive.txt").exists());
    assert!(!a.join(".git/rtm-sync").exists());
}

#[test]
#[cfg(feature = "linked")]
fn set_aside_finishes_after_a_stop_between_the_push_and_the_reset() {
    let dir = conflicted_clone("set aside repeated");
    let a = dir.join("a");
    // What a stopped set-aside leaves: the side branch on the remote at the clone's commit.
    git(
        &a,
        &["push", "--quiet", "origin", "HEAD:refs/heads/rtm-side"],
    );
    Vcs::Git
        .set_aside(&a.join("sub/todo.txt"), "rtm-side")
        .unwrap();
    assert_equals_the_remote(&dir);
}

#[test]
#[cfg(feature = "linked")]
fn set_aside_with_an_uncommitted_change_in_the_way_pushes_nothing() {
    let dir = conflicted_clone("set aside in the way");
    let (a, remote) = (dir.join("a"), dir.join("remote"));
    let todo = a.join("sub/todo.txt");
    std::fs::write(&todo, "one\nfrom a\nby hand\n").unwrap();
    let before = snapshot(&a);
    let result = Vcs::Git.set_aside(&todo, "rtm-side");
    assert!(matches!(result, Err(Error::Failed { .. })), "{result:?}");
    assert_eq!(snapshot(&a), before);
    assert_eq!(git(&remote, &["branch", "--list", "rtm-side"]), "");
}

#[cfg(feature = "linked")]
#[rstest]
#[case::empty("")]
#[case::with_a_space("a b")]
#[case::with_two_dots("x..y")]
#[case::with_a_leading_dash("-x")]
fn set_aside_refuses_a_name_that_is_not_a_branch_name(#[case] name: &str) {
    let dir = conflicted_clone("set aside bad name");
    let (a, remote) = (dir.join("a"), dir.join("remote"));
    let before = snapshot(&a);
    let result = Vcs::Git.set_aside(&a.join("sub/todo.txt"), name);
    assert!(
        matches!(result, Err(Error::Failed { .. })),
        "{name:?}: {result:?}"
    );
    assert_eq!(snapshot(&a), before);
    assert_eq!(git(&remote, &["branch", "--list"]).lines().count(), 1);
}

#[test]
fn discard_resets_to_the_remote_and_touches_nothing_there() {
    let dir = conflicted_clone("discard");
    let (a, remote) = (dir.join("a"), dir.join("remote"));
    let refs = git(&remote, &["for-each-ref"]);
    Vcs::Git.discard(&a.join("sub/todo.txt")).unwrap();
    assert_equals_the_remote(&dir);
    // No rebase the conflicting sync stopped is left.
    assert!(!Vcs::Git.is_conflicted(&a.join("sub/todo.txt")).unwrap());
    assert_eq!(git(&remote, &["for-each-ref"]), refs);
    Vcs::Git.sync(&a.join("sub/todo.txt")).unwrap();
}

#[test]
#[cfg(not(feature = "linked"))]
fn discard_keeps_an_uncommitted_change_in_another_file() {
    let dir = conflicting_clones("discard uncommitted");
    let a = dir.join("a");
    std::fs::write(a.join("other.txt"), "by hand\n").unwrap();
    git(&a, &["add", "other.txt"]);
    // Made before the sync: ending the stopped rebase drops what is changed during the stop.
    let result = Vcs::Git.sync(&a.join("sub/todo.txt"));
    assert!(matches!(result, Err(Error::Conflict)), "{result:?}");
    Vcs::Git.discard(&a.join("sub/todo.txt")).unwrap();
    assert_eq!(
        std::fs::read_to_string(a.join("other.txt")).unwrap(),
        "by hand\n"
    );
    // The reset unstages it.
    assert_eq!(git(&a, &["status", "--porcelain"]), "?? other.txt");
}

#[test]
#[cfg(feature = "linked")]
fn an_exit_with_no_commit_on_the_remote_fails() {
    let dir = empty_remote_and_clone("exit empty remote");
    let file = dir.join("c/todo.txt");
    // With no commit at all there is nothing to set aside.
    assert!(Vcs::Git.set_aside(&file, "rtm-side").is_err());
    std::fs::write(&file, "mine\n").unwrap();
    Vcs::Git.commit(&file, &add("mine")).unwrap();
    let head = git(&dir.join("c"), &["rev-parse", "HEAD"]);
    assert!(Vcs::Git.discard(&file).is_err());
    assert!(Vcs::Git.set_aside(&file, "rtm-side").is_err());
    assert_eq!(git(&dir.join("c"), &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&dir.join("remote"), &["for-each-ref"]), "");
}

#[test]
#[cfg(feature = "linked")]
fn has_unpushed_follows_the_branch_and_its_upstream() {
    let dir = remote_and_clones("unpushed");
    let todo = dir.join("a/sub/todo.txt");
    assert!(!Vcs::Git.has_unpushed(&todo).unwrap());
    std::fs::write(&todo, "one\ntwo\n").unwrap();
    Vcs::Git.commit(&todo, &add("two")).unwrap();
    assert!(Vcs::Git.has_unpushed(&todo).unwrap());
    Vcs::Git.sync(&todo).unwrap();
    assert!(!Vcs::Git.has_unpushed(&todo).unwrap());

    let dir = empty_remote_and_clone("unpushed empty remote");
    let file = dir.join("c/todo.txt");
    assert!(!Vcs::Git.has_unpushed(&file).unwrap());
    std::fs::write(&file, "first\n").unwrap();
    Vcs::Git.commit(&file, &add("first")).unwrap();
    assert!(Vcs::Git.has_unpushed(&file).unwrap());
}

#[test]
#[cfg(not(feature = "linked"))]
fn the_executable_backend_does_not_clone_or_set_aside() {
    let dir = scratch("no clone");
    let result = rtmsync::clone("/nowhere", &dir.join("c"), Some(&identity()));
    assert!(matches!(result, Err(Error::Unavailable(_))), "{result:?}");
    assert!(!dir.join("c").exists());
    let file = dir.join("todo.txt");
    let results = [
        rtmsync::set_config_home(&dir).err(),
        rtmsync::default_identity().err(),
        rtmsync::set_default_identity(&identity()).err(),
        Vcs::Git.set_aside(&file, "side").err(),
        Vcs::Git.has_unpushed(&file).err(),
        Vcs::Git.commit_removal(&[&file], &removal(&file)).err(),
    ];
    for result in results {
        assert!(matches!(result, Some(Error::Unavailable(_))), "{result:?}");
    }
}

/// The paths of the last commit, each with what happened to it.
#[cfg(feature = "linked")]
fn last_commit(dir: &Path) -> String {
    git(dir, &["show", "--name-status", "--format=%s", "HEAD"])
}

#[test]
#[cfg(feature = "linked")]
fn a_removal_is_committed_and_the_file_stays_on_the_disk() {
    let dir = repo("removal");
    let todo = dir.join("sub/todo.txt");
    Vcs::Git.commit(&todo, &add("first")).unwrap();

    Vcs::Git.commit_removal(&[&todo], &removal(&todo)).unwrap();

    assert_eq!(last_commit(&dir), "rtm: remove todo.txt\n\nD\tsub/todo.txt");
    assert!(todo.exists());
    assert_eq!(Vcs::Git.state(&todo).unwrap(), State::Untracked);
}

#[test]
#[cfg(feature = "linked")]
fn two_files_are_removed_in_one_commit_and_a_staged_change_stays() {
    let dir = repo("removal of two");
    let (todo, done) = (dir.join("sub/todo.txt"), dir.join("sub/done.txt"));
    std::fs::write(&done, "x Done\n").unwrap();
    Vcs::Git
        .commit_files(&[&todo, &done], &add("first"))
        .unwrap();
    std::fs::write(dir.join("other.txt"), "staged\n").unwrap();
    git(&dir, &["add", "other.txt"]);
    // A file that is gone from the disk already leaves the repository too.
    std::fs::remove_file(&done).unwrap();

    Vcs::Git
        .commit_removal(&[&todo, &done], &removal(&todo))
        .unwrap();

    assert_eq!(
        last_commit(&dir),
        "rtm: remove todo.txt\n\nD\tsub/done.txt\nD\tsub/todo.txt"
    );
    assert_eq!(git(&dir, &["rev-list", "--count", "HEAD"]), "2");
    assert_eq!(git(&dir, &["diff", "--cached", "--name-only"]), "other.txt");
}

#[rstest]
#[case::with_commits(true)]
#[case::without_one(false)]
#[cfg(feature = "linked")]
fn the_removal_of_an_untracked_file_commits_nothing(#[case] committed: bool) {
    let dir = repo("removal untracked");
    let todo = dir.join("sub/todo.txt");
    if committed {
        std::fs::write(dir.join("other.txt"), "first\n").unwrap();
        Vcs::Git
            .commit(&dir.join("other.txt"), &add("first"))
            .unwrap();
    }
    let commits = || git(&dir, &["rev-list", "--count", "--all"]);
    let before = commits();

    Vcs::Git.commit_removal(&[&todo], &removal(&todo)).unwrap();

    assert_eq!(commits(), before);
    assert!(todo.exists());
}

#[test]
#[cfg(feature = "linked")]
fn a_removal_reaches_the_remote_with_the_next_sync() {
    let dir = remote_and_clones("removal synced");
    let todo = dir.join("a/sub/todo.txt");

    Vcs::Git.commit_removal(&[&todo], &removal(&todo)).unwrap();
    Vcs::Git.sync(&todo).unwrap();

    assert_eq!(
        git(
            &dir.join("remote"),
            &["ls-tree", "-r", "--name-only", "HEAD"]
        ),
        ""
    );
}
