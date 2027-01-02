//! The phone's side for the tests: a `Keystore` with switches, which answers at once.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

pub(crate) struct Switches {
    /// The phone has a screen lock.
    pub(crate) secure: bool,
    /// A try with no prompt succeeds.
    pub(crate) silent: bool,
    /// The user accepts the prompt rather than dismissing it.
    pub(crate) accepts: bool,
    /// The phone's key is gone, until a new one wraps.
    pub(crate) destroyed: bool,
    /// Answers wait.
    pub(crate) held: bool,
    /// The `ask` of every `unwrap`, in order.
    pub(crate) tries: Vec<bool>,
    answer: Option<(i32, Vec<u8>)>,
}

#[derive(Clone)]
pub(crate) struct Phone(Arc<Mutex<Switches>>);

impl Default for Phone {
    fn default() -> Phone {
        Phone(Arc::new(Mutex::new(Switches {
            secure: true,
            silent: true,
            accepts: true,
            destroyed: false,
            held: false,
            tries: Vec::new(),
            answer: None,
        })))
    }
}

impl Phone {
    pub(crate) fn switches(&self) -> MutexGuard<'_, Switches> {
        self.0.lock().unwrap()
    }

    /// The lock over the store in `dir` on this phone, as an app start finds it.
    pub(crate) fn lock(&self, dir: &std::path::Path) -> Access {
        Access::new(dir.to_owned(), Box::new(self.clone()))
    }

    /// Makes the store in `dir` as a first start does.
    pub(crate) fn make_store(&self, dir: &std::path::Path) {
        let access = self.lock(dir);
        access.prepare();
        assert_eq!(access.poll(), Some(Event::Opened));
    }
}

/// A stand-in for the wrapping, which only has to be undone.
fn scramble(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().map(|byte| byte ^ 0x5a).collect()
}

impl Keystore for Phone {
    fn secure(&self) -> bool {
        self.switches().secure
    }

    fn wrap(&self, key: &[u8]) {
        let mut phone = self.switches();
        phone.destroyed = false;
        phone.answer = Some((WRAPPED, scramble(key)));
    }

    fn unwrap(&self, wrapped: &[u8], ask: bool) {
        let mut phone = self.switches();
        phone.tries.push(ask);
        let answer = if phone.destroyed {
            (DESTROYED, Vec::new())
        } else if phone.silent || (ask && phone.accepts) {
            (KEY, scramble(wrapped))
        } else if ask {
            (DISMISSED, Vec::new())
        } else {
            (CLOSED, Vec::new())
        };
        phone.answer = Some(answer);
    }

    fn poll(&self) -> Option<(i32, Vec<u8>)> {
        let mut phone = self.switches();
        if phone.held {
            return None;
        }
        phone.answer.take()
    }
}

/// A fresh, not yet existing directory under the system temp dir.
pub(crate) fn scratch(name: &str) -> PathBuf {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("rtmapp creds {pid} {call} {name}"));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}
