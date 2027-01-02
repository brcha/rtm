use std::time::Duration;

use super::*;

const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(20);

/// A worker whose first of two queued checks waits for the write lock, which the test holds.
fn blocked_worker(name: &str) -> (Worker, Arc<Leave>, todotxt::WriteLock, PathBuf) {
    let dir = std::env::temp_dir().join(format!("rtmapp test {} {name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("todo.txt");
    std::fs::write(&file, "Alpha\n").unwrap();
    let lock = todotxt::WriteLock::acquire(&rtmsync::lock_target(&file)).unwrap();
    let leave = Arc::<Leave>::default();
    let handles = Handles {
        ctx: egui::Context::default(),
        locks: LockDir::Shared,
        leave: leave.clone(),
    };
    let mut worker = Worker::start(Vcs::Git, handles);
    worker.check(dir.clone(), file.clone());
    worker.check(dir.clone(), file);
    (worker, leave, lock, dir)
}

#[test]
fn a_queued_job_is_waited_for_until_its_result_is_sent() {
    let (mut worker, leave, lock, dir) = blocked_worker("running-queued");
    assert!(!leave.wait_idle(SHORT));

    drop(lock);
    assert!(leave.wait_idle(LONG));
    assert_eq!(worker.poll().len(), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_job_left_in_the_queue_of_a_dropped_worker_is_not_waited_for() {
    let (worker, leave, lock, dir) = blocked_worker("running-dropped");
    drop(worker);
    assert!(!leave.wait_idle(SHORT));

    drop(lock);
    assert!(leave.wait_idle(LONG));
    let _ = std::fs::remove_dir_all(dir);
}
