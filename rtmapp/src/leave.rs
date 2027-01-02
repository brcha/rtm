//! Leaving the phone app: Android's main thread asks for it and waits, the app's thread does it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
#[cfg(any(test, target_os = "android"))]
use std::time::Duration;

#[derive(Default)]
pub struct Leave {
    /// A request the app has not taken yet.
    asked: AtomicBool,
    /// Whether the last request is handled; a request is made under this lock too.
    handled: Mutex<bool>,
    changed: Condvar,
}

impl Leave {
    #[cfg(any(test, target_os = "android"))]
    pub fn ask(&self) {
        let mut handled = self.handled.lock().unwrap();
        *handled = false;
        self.asked.store(true, Ordering::SeqCst);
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
}

#[cfg(test)]
#[path = "tests/leave_wait_tests.rs"]
mod wait_tests;
