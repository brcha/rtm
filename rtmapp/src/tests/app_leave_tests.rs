//! Leaving the app, as the activity asks for it; a step of the harness is one pass of `logic`.

use super::support_tests::*;
use super::*;
use egui_kittest::Harness;

const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(20);

/// The app on `a/todo.txt` of `remote_and_clones`, once its check and first sync are done.
fn synced(dir: &Path) -> Harness<'static, App> {
    let mut harness = synced_harness(dir);
    wait_idle(&mut harness);
    harness
}

fn add(harness: &mut Harness<'_, App>, item: &str) {
    let app = harness.state_mut();
    app.new_item = item.to_owned();
    app.add_item();
}

/// One pass after the request; whether it handled the leave.
fn leave(harness: &mut Harness<'_, App>) -> bool {
    harness.state().handles.leave.ask();
    harness.step();
    handled(harness)
}

fn handled(harness: &Harness<'_, App>) -> bool {
    harness.state().handles.leave.wait_handled(Duration::ZERO)
}

fn step_until_handled(harness: &mut Harness<'_, App>) {
    wait_until(harness, |app| {
        app.handles.leave.wait_handled(Duration::ZERO)
    });
}

fn syncing(harness: &Harness<'_, App>) -> bool {
    harness.state().repos[0].worker.syncing()
}

/// A write lock of another process on the file of the clone `a`.
fn hold_lock(dir: &Path) -> WriteLock {
    let file = dir.join("a/todo.txt").canonicalize().unwrap();
    WriteLock::acquire(&rtmsync::lock_target(&file)).unwrap()
}

fn remote_subjects(dir: &Path, count: usize) -> String {
    subjects(&dir.join("remote"), count)
}

#[test]
fn an_edit_just_before_leaving_is_committed_and_pushed() {
    let dir = remote_and_clones("ui-leave-edit", "Alpha\n");
    let mut harness = synced(&dir);

    add(&mut harness, "Beta");
    leave(&mut harness);
    step_until_handled(&mut harness);
    let file = std::fs::read_to_string(dir.join("a/todo.txt")).unwrap();
    assert!(file.contains("Beta"), "{file}");

    // Handled means written and queued; the worker commits and pushes after it.
    wait_idle(&mut harness);
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: add Beta");
    assert_eq!(remote_subjects(&dir, 1), "rtm: add Beta");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn waiting_for_git_work_after_a_leave_covers_its_commit_and_push() {
    let dir = remote_and_clones("ui-leave-destroy", "Alpha\n");
    let mut harness = synced(&dir);

    add(&mut harness, "Beta");
    assert!(leave(&mut harness));
    // No frame runs from here on, as when the activity is destroyed.
    assert!(harness.state().handles.leave.wait_idle(LONG));
    assert_eq!(remote_subjects(&dir, 1), "rtm: add Beta");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_task_of_the_repository_thread_is_waited_for() {
    let dir = remote_and_clones("ui-leave-task", "Alpha\n");
    let mut harness = synced(&dir);

    let lock = hold_lock(&dir);
    harness.state_mut().queue(Task::CheckUnpushed {
        name: "a".to_owned(),
        dir: dir.join("a").canonicalize().unwrap(),
    });
    assert!(!harness.state().handles.leave.wait_idle(SHORT));

    drop(lock);
    assert!(harness.state().handles.leave.wait_idle(LONG));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_leave_with_nothing_pending_is_handled_at_once_and_queues_a_sync() {
    let dir = remote_and_clones("ui-leave-clean", "Alpha\n");
    let mut harness = synced(&dir);
    assert!(!syncing(&harness));

    assert!(leave(&mut harness));
    assert!(syncing(&harness));
    wait_idle(&mut harness);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn changes_held_behind_a_commit_are_committed_one_by_one_before_the_sync() {
    let dir = remote_and_clones("ui-leave-held", "Alpha\n");
    let mut harness = synced(&dir);

    // The first is written at once; the others wait for its commit.
    for item in ["Beta", "Gamma", "Delta"] {
        add(&mut harness, item);
    }
    assert_eq!(harness.state().file().unwrap().pending.len(), 2);
    assert!(!leave(&mut harness));
    step_until_handled(&mut harness);
    assert!(harness.state().file().unwrap().pending.is_empty());

    wait_idle(&mut harness);
    assert_eq!(
        remote_subjects(&dir, 3),
        "rtm: add Delta\nrtm: add Gamma\nrtm: add Beta"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn changes_behind_a_running_sync_are_written_and_synced_after_it() {
    let dir = remote_and_clones("ui-leave-running", "Alpha\n");
    let mut harness = synced(&dir);

    let lock = hold_lock(&dir);
    harness.state_mut().sync_now(Instant::now());
    add(&mut harness, "Beta");
    assert!(!leave(&mut harness));
    assert!(!harness.state().handles.leave.wait_handled(SHORT));
    let file = std::fs::read_to_string(dir.join("a/todo.txt")).unwrap();
    assert_eq!(file, "Alpha\n");

    drop(lock);
    step_until_handled(&mut harness);
    assert_eq!(file_lines(&dir.join("a")).len(), 2);
    wait_idle(&mut harness);
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: add Beta");
    assert_eq!(remote_subjects(&dir, 1), "rtm: add Beta");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_leave_with_a_file_outside_a_repository_is_handled_at_once() {
    let dir = temp_dir("ui-leave-plain");
    let mut harness = harness(&dir, "Alpha\n", |config| config.sync = true);
    assert!(harness.state().repos.is_empty());

    add(&mut harness, "Beta");
    assert!(leave(&mut harness));
    assert_eq!(file_lines(&dir).len(), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_timed_sync_waits_until_the_app_is_back() {
    let dir = remote_and_clones("ui-leave-timer", "Alpha\n");
    let mut harness = synced(&dir);
    assert!(leave(&mut harness));
    wait_idle(&mut harness);

    let app = harness.state_mut();
    let minutes = app.config.sync_interval_minutes;
    let due = app.repos[0].last_sync + Duration::from_secs(minutes * 60);
    app.tick(due);
    assert!(!syncing(&harness));

    let app = harness.state_mut();
    app.handles.leave.resumed();
    app.tick(due);
    assert!(syncing(&harness));
    wait_idle(&mut harness);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_second_leave_syncs_again() {
    let dir = remote_and_clones("ui-leave-twice", "Alpha\n");
    let mut harness = synced(&dir);

    for _ in 0..2 {
        assert!(leave(&mut harness));
        assert!(syncing(&harness));
        wait_idle(&mut harness);
        assert!(!syncing(&harness));
    }
    let _ = std::fs::remove_dir_all(dir);
}
