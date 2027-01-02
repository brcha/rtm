//! The lock over the sign-in store: when it opens, when the user is asked, and what it then gives
//! `rtmsync`. The phone's side of it is `Keystore`.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rtmsync::{CredentialKind, Credentials, HostKey};

use crate::creds::{self, DataKey, SshKey, Token};

// The codes of the phone's answers, each with its bytes.
/// The data key, wrapped.
pub const WRAPPED: i32 = 0;
/// The data key, unwrapped.
pub const KEY: i32 = 1;
/// Refused with no prompt shown.
pub const CLOSED: i32 = 2;
/// The user dismissed the prompt.
pub const DISMISSED: i32 = 3;
/// The phone's key is gone.
pub const DESTROYED: i32 = 4;
/// Anything else; the bytes say what.
pub const FAILED: i32 = 5;

/// The line of a lock that cannot open on this phone.
pub const NO_SCREEN_LOCK: &str =
    "set a screen lock on this phone; the key and tokens are kept behind it.";

/// The phone's side of the lock. No method waits: an answer comes later, through `poll`.
pub trait Keystore: Send + Sync {
    /// Whether the phone has a screen lock.
    fn secure(&self) -> bool;
    /// Starts encrypting the data key under a new key of the phone's.
    fn wrap(&self, key: &[u8]);
    /// Starts decrypting the data key with no prompt; when that is refused and `ask` is set, shows
    /// the phone's prompt.
    fn unwrap(&self, wrapped: &[u8], ask: bool);
    /// The answer that arrived since the last call: one of the codes above and its bytes.
    fn poll(&self) -> Option<(i32, Vec<u8>)>;
}

/// An answer of the phone. It has no `Debug`, as it can hold the data key.
enum Answer {
    Wrapped(Vec<u8>),
    Key(Vec<u8>),
    Closed,
    Dismissed,
    Destroyed,
    Failed(String),
}

impl Answer {
    fn from_code(code: i32, bytes: Vec<u8>) -> Answer {
        match code {
            WRAPPED => Answer::Wrapped(bytes),
            KEY => Answer::Key(bytes),
            CLOSED => Answer::Closed,
            DISMISSED => Answer::Dismissed,
            DESTROYED => Answer::Destroyed,
            FAILED => Answer::Failed(String::from_utf8_lossy(&bytes).into_owned()),
            code => Answer::Failed(format!("the phone answered with the unknown code {code}.")),
        }
    }
}

/// What `poll` found changed.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Opened,
    /// The lock stays closed.
    Refused,
    /// The store was lost with the phone's key, and a new one is being made.
    StartedOver,
    Failed(String),
}

/// The lock; its clones are the same one.
#[derive(Clone)]
pub struct Access(Arc<Shared>);

struct Shared {
    dir: PathBuf,
    phone: Box<dyn Keystore>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The private SSH key, there while the lock is open.
    ssh_key: Option<String>,
    /// The public key line of the store.
    public_key: Option<String>,
    /// The data key, there while the lock is open.
    key: Option<DataKey>,
    /// The saved tokens by repository, read when the lock opens.
    tokens: HashMap<String, Token>,
    /// The repositories with a saved token, known while the lock is closed too.
    saved: HashSet<String>,
    /// The token of the clone under way.
    cloning: Option<Token>,
    hosts: Vec<HostKey>,
    operation: Option<Operation>,
    /// The user was asked, so no automatic sync asks again.
    asked: bool,
}

/// What the phone is doing.
enum Operation {
    /// Wrapping a new data key.
    Make(Box<(DataKey, SshKey)>),
    /// Unwrapping the data key. `again` repeats a try with no prompt with one, for a request of the
    /// user that came while it was under way.
    Open {
        wrapped: Vec<u8>,
        ask: bool,
        again: bool,
    },
}

impl Access {
    /// The lock over the store in `dir`, closed.
    pub fn new(dir: PathBuf, phone: Box<dyn Keystore>) -> Access {
        let state = Mutex::new(State {
            hosts: creds::known_hosts(&dir),
            public_key: creds::public_key(&dir),
            saved: creds::token_names(&dir),
            ..State::default()
        });
        Access(Arc::new(Shared { dir, phone, state }))
    }

    pub fn is_open(&self) -> bool {
        self.state().ssh_key.is_some()
    }

    /// Whether the phone has a screen lock.
    pub fn secure(&self) -> bool {
        self.0.phone.secure()
    }

    /// The line a Git host takes; `None` while there is no store.
    pub fn public_key(&self) -> Option<String> {
        self.state().public_key.clone()
    }

    /// Whether a store is being made.
    pub fn is_making(&self) -> bool {
        matches!(self.state().operation, Some(Operation::Make(_)))
    }

    /// Whether another key than `key` is accepted for its host.
    pub fn changed(&self, key: &HostKey) -> bool {
        (self.state().hosts.iter())
            .any(|known| known.host == key.host && known.fingerprint != key.fingerprint)
    }

    /// Accepts `key` for its host, in place of any other.
    pub fn trust(&self, key: HostKey) -> io::Result<()> {
        let mut state = self.state();
        let mut hosts = state.hosts.clone();
        hosts.retain(|known| known.host != key.host);
        hosts.push(key);
        creds::write_known_hosts(&self.0.dir, &hosts)?;
        state.hosts = hosts;
        Ok(())
    }

    pub fn has_token(&self, name: &str) -> bool {
        self.state().saved.contains(name)
    }

    /// Saves `token` for the repository `name`, which only an open lock can.
    pub fn save_token(&self, name: &str, token: Token) -> Result<(), String> {
        let failed = |why: &str| format!("the token could not be saved: {why}");
        let mut state = self.state();
        let Some(key) = &state.key else {
            return Err(failed("the phone was not unlocked."));
        };
        creds::write_token(&self.0.dir, key, name, &token).map_err(|e| failed(&e.to_string()))?;
        state.saved.insert(name.to_owned());
        state.tokens.insert(name.to_owned(), token);
        Ok(())
    }

    pub fn remove_token(&self, name: &str) -> io::Result<()> {
        let mut state = self.state();
        creds::remove_token(&self.0.dir, name)?;
        state.saved.remove(name);
        state.tokens.remove(name);
        Ok(())
    }

    /// The token of the clone under way, `None` once it is over.
    pub fn set_clone_token(&self, token: Option<Token>) {
        self.state().cloning = token;
    }

    /// Saves the token of the clone that succeeded for its repository `name`.
    pub fn keep_clone_token(&self, name: &str) -> Result<(), String> {
        let token = self.state().cloning.take();
        token.map_or(Ok(()), |token| self.save_token(name, token))
    }

    /// Makes the store, which opens the lock, where there is none and the phone has a screen lock.
    pub fn prepare(&self) {
        let mut state = self.state();
        if state.operation.is_none()
            && matches!(creds::wrapped_key(&self.0.dir), Ok(None))
            && self.0.phone.secure()
            && let Err(e) = self.make(&mut state)
        {
            log::error!("{e}");
        }
    }

    /// Starts opening the lock, unless it is open or opening already. The phone may show its prompt
    /// only if `by_user` or nobody was asked yet. An error says why it cannot start.
    pub fn open(&self, by_user: bool) -> Result<(), String> {
        let mut state = self.state();
        if state.ssh_key.is_some() {
            return Ok(());
        }
        match &mut state.operation {
            Some(Operation::Open { ask, again, .. }) => {
                *again |= by_user && !*ask;
                return Ok(());
            }
            Some(Operation::Make(_)) => return Ok(()),
            None => {}
        }
        if !self.0.phone.secure() {
            return Err(NO_SCREEN_LOCK.to_owned());
        }
        match creds::wrapped_key(&self.0.dir) {
            Ok(Some(wrapped)) => {
                let ask = by_user || !state.asked;
                self.unwrap(&mut state, wrapped, ask);
                Ok(())
            }
            Ok(None) => self.make(&mut state),
            Err(e) => Err(format!("the sign-in store could not be read: {e}")),
        }
    }

    /// Acts on the phone's answer, if one arrived, and says what changed.
    pub fn poll(&self) -> Option<Event> {
        let (code, bytes) = self.0.phone.poll()?;
        let mut state = self.state();
        let answer = Answer::from_code(code, bytes);
        match (state.operation.take()?, answer) {
            (Operation::Make(made), Answer::Wrapped(wrapped)) => {
                let (key, ssh) = *made;
                Some(match creds::create(&self.0.dir, &key, &wrapped, &ssh) {
                    Ok(()) => {
                        state.ssh_key = Some(ssh.private);
                        state.public_key = Some(ssh.public);
                        state.key = Some(key);
                        Event::Opened
                    }
                    Err(e) => Event::Failed(format!("the SSH key could not be saved: {e}")),
                })
            }
            (Operation::Open { .. }, Answer::Key(key)) => Some(self.read(&mut state, &key)),
            (
                Operation::Open {
                    wrapped,
                    again: true,
                    ..
                },
                Answer::Closed,
            ) => {
                self.unwrap(&mut state, wrapped, true);
                None
            }
            (Operation::Open { .. }, Answer::Destroyed) => Some(self.start_over(&mut state)),
            (_, Answer::Closed | Answer::Dismissed) => Some(Event::Refused),
            (_, Answer::Failed(reason)) => Some(Event::Failed(reason)),
            // The operation is dropped, so the next request starts over.
            _ => Some(Event::Failed(
                "the phone gave an unexpected answer.".to_owned(),
            )),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn unwrap(&self, state: &mut State, wrapped: Vec<u8>, ask: bool) {
        state.asked |= ask;
        self.0.phone.unwrap(&wrapped, ask);
        state.operation = Some(Operation::Open {
            wrapped,
            ask,
            again: false,
        });
    }

    fn make(&self, state: &mut State) -> Result<(), String> {
        let (Some(key), Some(ssh)) = (DataKey::new(), SshKey::generate()) else {
            return Err("the SSH key could not be made.".to_owned());
        };
        self.0.phone.wrap(key.bytes());
        state.operation = Some(Operation::Make(Box::new((key, ssh))));
        Ok(())
    }

    /// Reads the store under the data key the phone gave back; one that does not open is lost.
    fn read(&self, state: &mut State, key: &[u8]) -> Event {
        let Some(key) = DataKey::from_bytes(key) else {
            return self.start_over(state);
        };
        let read = creds::ssh_key(&self.0.dir, &key)
            .and_then(|ssh_key| Ok(ssh_key.zip(creds::tokens(&self.0.dir, &key)?)));
        match read {
            Ok(Some((ssh_key, tokens))) => {
                state.ssh_key = Some(ssh_key);
                state.tokens = tokens;
                state.key = Some(key);
                Event::Opened
            }
            Ok(None) => self.start_over(state),
            Err(e) => Event::Failed(format!("the sign-in store could not be read: {e}")),
        }
    }

    fn start_over(&self, state: &mut State) -> Event {
        state.public_key = None;
        state.saved.clear();
        state.tokens.clear();
        if let Err(e) = creds::discard(&self.0.dir) {
            return Event::Failed(format!("the lost sign-in store could not be removed: {e}"));
        }
        if self.0.phone.secure()
            && let Err(e) = self.make(state)
        {
            log::error!("{e}");
        }
        Event::StartedOver
    }
}

/// Runs on the threads of the sync, so it only reads what is open already.
impl rtmsync::Access for Access {
    fn credentials(&self, url: &str, kind: CredentialKind) -> Option<Credentials> {
        let state = self.state();
        let ssh_key = state.ssh_key.as_ref()?;
        match kind {
            CredentialKind::SshKey => Some(Credentials::SshKey(ssh_key.clone())),
            // A token goes only over HTTPS, and only to the address it was typed for: a sync of
            // another repository may ask while a clone is under way.
            CredentialKind::Token if kind_of(url) == Some(CredentialKind::Token) => {
                let mut tokens = state.cloning.iter().chain(state.tokens.values());
                let token = tokens.find(|token| repository(&token.url) == repository(url))?;
                let user = Some(token.user.as_str()).filter(|user| !user.is_empty());
                // shortcut: a percent-encoded user name in the address is sent as written,
                // decode it if a Git host needs one.
                let user = user.or_else(|| user_in(&token.url)).unwrap_or("git");
                Some(Credentials::Token {
                    user: user.to_owned(),
                    token: token.secret.0.clone(),
                })
            }
            CredentialKind::Token => None,
        }
    }

    fn trusts(&self, key: &HostKey) -> bool {
        self.state().hosts.contains(key)
    }
}

/// What two addresses of one repository share. libgit2 asks with the scheme in lower case and no
/// default port, and a forge may redirect to the name ending in `.git`.
fn repository(address: &str) -> Option<(String, &str)> {
    let (scheme, rest) = address.split_once("://")?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = host.strip_suffix(":443").unwrap_or(host);
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    Some((format!("{scheme}://{host}").to_ascii_lowercase(), path))
}

/// The user name the address carries, as in `https://user@host/…`.
fn user_in(address: &str) -> Option<&str> {
    let (_, rest) = address.split_once("://")?;
    let (user, _) = rest.split('/').next()?.rsplit_once('@')?;
    user.split(':').next().filter(|user| !user.is_empty())
}

/// What the remote at `address` asks for: a token over HTTPS, the key over SSH, which is also the
/// `[user@]host:path` form. Nothing else signs in.
pub fn kind_of(address: &str) -> Option<CredentialKind> {
    if let Some((scheme, _)) = address.split_once("://") {
        return match scheme.to_ascii_lowercase().as_str() {
            "https" => Some(CredentialKind::Token),
            "ssh" => Some(CredentialKind::SshKey),
            _ => None,
        };
    }
    // A slash before the colon makes it a path, and one letter before it a Windows drive.
    let (host, _) = address.split_once(':')?;
    (host.len() > 1 && !host.contains(['/', '\\'])).then_some(CredentialKind::SshKey)
}

#[cfg(test)]
#[path = "tests/access_support_tests.rs"]
pub(crate) mod support_tests;

#[cfg(test)]
#[path = "tests/access_lock_tests.rs"]
mod lock_tests;

#[cfg(test)]
#[path = "tests/access_provider_tests.rs"]
mod provider_tests;
