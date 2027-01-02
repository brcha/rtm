use std::sync::Arc;

use super::*;

const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(20);

/// A request the app has taken.
fn taken() -> Arc<Leave> {
    let leave = Arc::<Leave>::default();
    leave.ask();
    assert!(leave.take_asked());
    assert!(!leave.take_asked());
    leave
}

#[test]
fn a_wait_ends_once_another_thread_has_handled_the_request() {
    let leave = taken();
    let app = leave.clone();
    let thread = std::thread::spawn(move || app.handled());
    assert!(leave.wait_handled(LONG));
    thread.join().unwrap();
}

#[test]
fn a_wait_for_a_request_nothing_handles_gives_up_at_its_limit() {
    assert!(!taken().wait_handled(SHORT));
}

#[test]
fn a_new_request_is_not_handled_by_the_last_one() {
    let leave = taken();
    leave.handled();
    assert!(leave.wait_handled(SHORT));
    leave.ask();
    assert!(!leave.wait_handled(SHORT));
}

#[test]
fn a_request_the_app_has_not_taken_is_not_reported_as_handled() {
    let leave = taken();
    leave.ask();
    // The app finishing the request before this one.
    leave.handled();
    assert!(!leave.wait_handled(SHORT));
}
