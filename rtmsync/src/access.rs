//! What a remote asks for that a phone cannot get from the system: credentials and the trust of an
//! SSH host key. The app answers through one provider registered at its start.

use std::fmt;
use std::sync::OnceLock;

/// The app's answers for the operations that reach a remote. Registered once with `set_access`.
///
/// Both methods are called on the thread that runs the operation, under the write lock, and must
/// not wait for the user.
pub trait Access: Send + Sync {
    /// The credentials for `url`, of the kind the remote accepts. `None` when there are none to
    /// give, for example while the app's lock is closed.
    fn credentials(&self, url: &str, kind: CredentialKind) -> Option<Credentials>;

    /// Whether `key` is the host key the user has accepted for its host.
    fn trusts(&self, key: &HostKey) -> bool;
}

/// What a remote accepts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CredentialKind {
    /// A user name with an access token, over HTTPS.
    Token,
    /// A private key, over SSH.
    SshKey,
}

/// What the provider gives for a remote. It prints only the name of its kind, so that no error or
/// log line can hold a secret.
pub enum Credentials {
    /// A user name with an access token.
    Token { user: String, token: String },
    /// A private key as PEM text with no passphrase.
    SshKey(String),
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Credentials::Token { .. } => "Credentials::Token",
            Credentials::SshKey(_) => "Credentials::SshKey",
        })
    }
}

/// The host key an SSH server presented.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostKey {
    pub host: String,
    /// `SHA256:` followed by the unpadded base64 of the key's SHA-256, as OpenSSH prints it.
    pub fingerprint: String,
}

/// The name and email a clone's commits carry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Identity {
    pub name: String,
    pub email: String,
}

/// The registered provider; the linked backend reads it.
pub(crate) static ACCESS: OnceLock<Box<dyn Access>> = OnceLock::new();

/// Registers the provider for the life of the process. A second call returns its argument and
/// changes nothing.
pub fn set_access(access: Box<dyn Access>) -> Result<(), Box<dyn Access>> {
    ACCESS.set(access)
}

#[cfg(test)]
#[path = "tests/access_debug_tests.rs"]
mod debug_tests;
