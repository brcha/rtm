//! Leaving the phone app: Android's main thread asks for it and waits, the app's thread does it.
//! The running and queued Git jobs are counted here, for the wait before the process ends.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
#[cfg(any(test, target_os = "android"))]
use std::time::Duration;

#[derive(Default)]
pub struct Leave {
    /// A request the app has not taken yet.
    asked: AtomicBool,
    /// Whether the app is not in front: from a request until the activity resumes.
    away: AtomicBool,
    /// Whether the last request is handled; a request is made under this lock too.
    handled: Mutex<bool>,
    changed: Condvar,
    /// The Git jobs that are running or queued.
    jobs: Mutex<usize>,
    ended: Condvar,
}

/// One job of Git work, counted until it is dropped.
pub struct Running(Arc<Leave>);

impl Drop for Running {
    fn drop(&mut self) {
        *self.0.jobs.lock().unwrap() -= 1;
        self.0.ended.notify_all();
    }
}

impl Leave {
    #[cfg(any(test, target_os = "android"))]
    pub fn ask(&self) {
        let mut handled = self.handled.lock().unwrap();
        *handled = false;
        self.away.store(true, Ordering::SeqCst);
        self.asked.store(true, Ordering::SeqCst);
    }

    #[cfg(any(test, target_os = "android"))]
    pub fn resumed(&self) {
        self.away.store(false, Ordering::SeqCst);
    }

    pub fn away(&self) -> bool {
        self.away.load(Ordering::SeqCst)
    }

    /// Whether the app is being left, once per request.
    pub fn take_asked(&self) -> bool {
        self.asked.swap(false, Ordering::SeqCst)
    }

    pub fn handled(&self) {
        let mut handled = self.handled.lock().unwrap();
        // A request not taken yet is not the one that was just handled.
        if !self.asked.load(Ordering::SeqCst) {
            *handled = true;
            self.changed.notify_all();
        }
    }

    /// Waits for `handled`, at most `limit`, and says whether it came.
    #[cfg(any(test, target_os = "android"))]
    pub fn wait_handled(&self, limit: Duration) -> bool {
        let handled = self.handled.lock().unwrap();
        let (handled, _) = (self.changed)
            .wait_timeout_while(handled, limit, |handled| !*handled)
            .unwrap();
        *handled
    }

    pub fn running(self: &Arc<Self>) -> Running {
        *self.jobs.lock().unwrap() += 1;
        Running(self.clone())
    }

    /// Waits until no job is counted, at most `limit`, and says whether none is.
    #[cfg(any(test, target_os = "android"))]
    pub fn wait_idle(&self, limit: Duration) -> bool {
        let jobs = self.jobs.lock().unwrap();
        let (jobs, _) = (self.ended)
            .wait_timeout_while(jobs, limit, |jobs| *jobs > 0)
            .unwrap();
        *jobs == 0
    }
}

#[cfg(test)]
#[path = "tests/leave_wait_tests.rs"]
mod wait_tests;
