//! The files of the sign-in store in `creds/`, beside the config. Only this module writes there.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{ECDSA_P384_SHA384_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use rtmsync::HostKey;

/// The data key as the phone wrapped it. Written last, so a store that has it is complete.
const WRAPPED_KEY: &str = "key";
const SSH_KEY: &str = "ssh_key";
const SSH_PUBLIC_KEY: &str = "ssh_key.pub";
const KNOWN_HOSTS: &str = "known_hosts";
/// One sealed file per repository, named after it.
const TOKENS: &str = "tokens";

/// A token as typed or saved. Its `Debug` shows nothing of it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(pub String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// A token with the address it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub url: String,
    /// The typed user name; empty when none was.
    pub user: String,
    pub secret: Secret,
}

/// The key the store's secrets are sealed under. It has no `Debug`, so no log line can hold it.
pub struct DataKey([u8; 32]);

impl DataKey {
    pub fn new() -> Option<DataKey> {
        let mut bytes = [0; 32];
        SystemRandom::new().fill(&mut bytes).ok()?;
        Some(DataKey(bytes))
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<DataKey> {
        bytes.try_into().ok().map(DataKey)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// `data` encrypted for `role`, which `open` has to name again, so one file cannot stand in for
    /// another: a random nonce, then the ciphertext.
    pub fn seal(&self, role: &str, data: &[u8]) -> Option<Vec<u8>> {
        let mut nonce = [0; NONCE_LEN];
        SystemRandom::new().fill(&mut nonce).ok()?;
        let mut text = data.to_vec();
        self.cipher()?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(role),
                &mut text,
            )
            .ok()?;
        Some([&nonce[..], &text].concat())
    }

    /// `None` for anything `seal` did not write under this key and `role`.
    pub fn open(&self, role: &str, sealed: &[u8]) -> Option<Vec<u8>> {
        let (nonce, text) = sealed.split_at_checked(NONCE_LEN)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let mut text = text.to_vec();
        let length = self
            .cipher()?
            .open_in_place(nonce, Aad::from(role), &mut text)
            .ok()?
            .len();
        text.truncate(length);
        Some(text)
    }

    fn cipher(&self) -> Option<LessSafeKey> {
        let key = UnboundKey::new(&AES_256_GCM, &self.0).ok()?;
        Some(LessSafeKey::new(key))
    }
}

/// The app's SSH key, ECDSA on P-384. It has no `Debug`.
pub struct SshKey {
    /// PKCS#8 as PEM text with no passphrase.
    pub private: String,
    /// The line a Git host takes.
    pub public: String,
}

impl SshKey {
    pub fn generate() -> Option<SshKey> {
        const KIND: &str = "ecdsa-sha2-nistp384";
        let algorithm = &ECDSA_P384_SHA384_FIXED_SIGNING;
        let rng = SystemRandom::new();
        let document = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).ok()?;
        let pair = EcdsaKeyPair::from_pkcs8(algorithm, document.as_ref(), &rng).ok()?;

        let mut private = "-----BEGIN PRIVATE KEY-----\n".to_owned();
        for line in STANDARD.encode(document.as_ref()).as_bytes().chunks(64) {
            private.extend(line.iter().map(|&byte| char::from(byte)));
            private.push('\n');
        }
        private.push_str("-----END PRIVATE KEY-----\n");

        // OpenSSH's public key blob: each part after its length.
        let mut blob = Vec::new();
        for part in [KIND.as_bytes(), b"nistp384", pair.public_key().as_ref()] {
            blob.extend_from_slice(&u32::try_from(part.len()).ok()?.to_be_bytes());
            blob.extend_from_slice(part);
        }
        let public = format!("{KIND} {} rtm", STANDARD.encode(blob));
        Some(SshKey { private, public })
    }
}

/// Writes a new store: `ssh` with its private key sealed under `key`, then `wrapped`.
pub fn create(dir: &Path, key: &DataKey, wrapped: &[u8], ssh: &SshKey) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    // A token of an earlier key would read as a lost one.
    remove_tokens(dir)?;
    let sealed = key
        .seal(SSH_KEY, ssh.private.as_bytes())
        .ok_or_else(|| io::Error::other("the SSH key could not be encrypted"))?;
    std::fs::write(dir.join(SSH_KEY), sealed)?;
    std::fs::write(dir.join(SSH_PUBLIC_KEY), format!("{}\n", ssh.public))?;
    // Renamed into place: half a wrapped key would never open and never be replaced.
    let partial = dir.join("key.tmp");
    std::fs::write(&partial, wrapped)?;
    std::fs::rename(partial, dir.join(WRAPPED_KEY))
}

/// The wrapped data key; `None` where there is no store.
pub fn wrapped_key(dir: &Path) -> io::Result<Option<Vec<u8>>> {
    found(std::fs::read(dir.join(WRAPPED_KEY)))
}

/// The private SSH key; `None` when it is missing or does not open under `key`.
pub fn ssh_key(dir: &Path, key: &DataKey) -> io::Result<Option<String>> {
    let sealed = found(std::fs::read(dir.join(SSH_KEY)))?;
    Ok(sealed
        .and_then(|sealed| key.open(SSH_KEY, &sealed))
        .and_then(|text| String::from_utf8(text).ok()))
}

/// Removes the data key and what is sealed under it; the accepted host keys stay. The data key goes
/// first, so that a store cut short is made again.
pub fn discard(dir: &Path) -> io::Result<()> {
    for name in [WRAPPED_KEY, SSH_KEY, SSH_PUBLIC_KEY] {
        found(std::fs::remove_file(dir.join(name)))?;
    }
    remove_tokens(dir)
}

fn remove_tokens(dir: &Path) -> io::Result<()> {
    found(std::fs::remove_dir_all(dir.join(TOKENS))).map(drop)
}

/// The repositories a token is saved for.
pub fn token_names(dir: &Path) -> HashSet<String> {
    let entries = std::fs::read_dir(dir.join(TOKENS));
    (entries.into_iter().flatten().flatten())
        .filter_map(|entry| entry.file_name().into_string().ok())
        // A repository name starts with no dot, so this leaves out a file cut short.
        .filter(|name| !name.starts_with('.'))
        .collect()
}

/// The saved tokens by repository; `None` when one does not open under `key`.
pub fn tokens(dir: &Path, key: &DataKey) -> io::Result<Option<HashMap<String, Token>>> {
    let read = |name: String| {
        let sealed = std::fs::read(dir.join(TOKENS).join(&name))?;
        let text = key.open(&token_role(&name), &sealed);
        Ok(text.and_then(|text| {
            let text = String::from_utf8(text).ok()?;
            let mut parts = text.splitn(3, '\n');
            let token = Token {
                url: parts.next()?.to_owned(),
                user: parts.next()?.to_owned(),
                secret: Secret(parts.next()?.to_owned()),
            };
            Some((name, token))
        }))
    };
    token_names(dir).into_iter().map(read).collect()
}

/// Saves `token` for the repository `name`, in place of any it had.
pub fn write_token(dir: &Path, key: &DataKey, name: &str, token: &Token) -> io::Result<()> {
    let tokens = dir.join(TOKENS);
    std::fs::create_dir_all(&tokens)?;
    // No part holds a line break: each comes from a field of one line.
    let text = format!("{}\n{}\n{}", token.url, token.user, token.secret.0);
    let sealed = key
        .seal(&token_role(name), text.as_bytes())
        .ok_or_else(|| io::Error::other("the token could not be encrypted"))?;
    // Renamed into place: half a token would read as a lost key.
    let partial = tokens.join(format!(".{name}.tmp"));
    std::fs::write(&partial, sealed)?;
    std::fs::rename(partial, tokens.join(name))
}

pub fn remove_token(dir: &Path, name: &str) -> io::Result<()> {
    found(std::fs::remove_file(dir.join(TOKENS).join(name))).map(drop)
}

/// A token's file opens only under its repository's name.
fn token_role(name: &str) -> String {
    format!("{TOKENS}/{name}")
}

/// The host keys the user accepted, one `host fingerprint` line each. A file that cannot be read
/// trusts no host.
pub fn known_hosts(dir: &Path) -> Vec<HostKey> {
    let text = std::fs::read_to_string(dir.join(KNOWN_HOSTS)).unwrap_or_default();
    text.lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(host, fingerprint)| HostKey {
            host: host.to_owned(),
            fingerprint: fingerprint.to_owned(),
        })
        .collect()
}

/// Writes `hosts` as the accepted host keys.
pub fn write_known_hosts(dir: &Path, hosts: &[HostKey]) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let lines: String = (hosts.iter())
        .map(|key| format!("{} {}\n", key.host, key.fingerprint))
        .collect();
    std::fs::write(dir.join(KNOWN_HOSTS), lines)
}

/// The public key line of the store in `dir`; `None` where there is no complete store.
pub fn public_key(dir: &Path) -> Option<String> {
    wrapped_key(dir).ok()??;
    let line = std::fs::read_to_string(dir.join(SSH_PUBLIC_KEY)).ok()?;
    Some(line.trim_end().to_owned())
}

/// `result`, with a file that is not there as `None`.
fn found<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
#[path = "tests/creds_store_tests.rs"]
mod store_tests;

#[cfg(all(test, unix))]
#[path = "tests/creds_key_tests.rs"]
mod key_tests;
