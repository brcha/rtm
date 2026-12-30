//! Synchronisation of a todo.txt file through the version control system it lives in.

use std::path::{Path, PathBuf};

mod access;
mod change;

// Android and iOS drive Git through git2; so does a desktop build with the `linked` feature, for
// tests. Every other target runs the `git` and `pijul` executables.
#[cfg(any(target_os = "android", target_os = "ios", feature = "linked"))]
#[path = "linked.rs"]
mod backend;
#[cfg(not(any(target_os = "android", target_os = "ios", feature = "linked")))]
#[path = "executable.rs"]
mod backend;

// The listing part runs on the desktop in tests; the part that hands the roots to libgit2 is
// Android's.
#[cfg(any(target_os = "android", test))]
mod roots;

pub use access::{Access, CredentialKind, Credentials, HostKey, Identity, set_access};
pub use change::Change;

type Cause = Box<dyn std::error::Error + Send + Sync>;

/// Why an operation on a repository did not succeed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The version control system cannot be used, for example because it is not installed.
    #[error(transparent)]
    Unavailable(Cause),
    /// The version control system ran and reported a failure.
    #[error(transparent)]
    Failed(Cause),
    /// The pull left the repository conflicted; the user resolves it by hand before syncing again.
    #[error("the repository has conflicts to resolve by hand")]
    Conflict,
    /// A network call ran too long and was given up. Only the executable backend reports it; the
    /// linked backend reports every network failure as `Failed`.
    #[error(transparent)]
    Timeout(Cause),
    /// The remote asks for credentials and the provider has none to give, or no provider is
    /// registered.
    #[error("the remote needs credentials and none are available")]
    CredentialsMissing,
    /// The remote refused the credentials the provider gave.
    #[error("the remote refused the credentials")]
    CredentialsRefused,
    /// The SSH host key is not one the provider trusts.
    #[error("the host key of {} is not trusted: {}", .0.host, .0.fingerprint)]
    UntrustedHostKey(HostKey),
    /// The server's certificate does not verify. The message is the library's.
    #[error(transparent)]
    Certificate(Cause),
}

/// The state of a file in its repository, which rtm checks when it opens the file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    /// Tracked, with nothing uncommitted.
    Clean,
    /// Tracked, with uncommitted changes (staged or not), or added and never committed.
    Modified,
    /// Not tracked, and not ignored.
    Untracked,
    /// Excluded by the repository's ignore rules (`.gitignore`, Pijul's `.ignore`).
    Ignored,
}

/// A version control system, recognised by the marker its repositories carry.
///
/// On the linked backend every method first removes leftover lock files and finishes an
/// interrupted sync, which may rewrite the repository's files: a caller reads a file after the
/// call, not before.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Vcs {
    Git,
    Pijul,
}

impl Vcs {
    pub const ALL: [Vcs; 2] = [Vcs::Git, Vcs::Pijul];

    pub fn marker(self) -> &'static str {
        match self {
            Vcs::Git => ".git",
            Vcs::Pijul => ".pijul",
        }
    }

    pub fn is_tracked(self, file: &Path) -> Result<bool, Error> {
        backend::is_tracked(self, file)
    }

    /// The state of `file` in its repository. A missing file is not classified reliably: Git
    /// reports a deleted tracked file as `Modified`, Pijul a missing untracked one as `Ignored`.
    pub fn state(self, file: &Path) -> Result<State, Error> {
        backend::state(self, file)
    }

    /// Whether the repository holding `file` is in a state rtm must leave to the user: unmerged
    /// paths or a rebase or merge stopped half-way (Git), or conflict markers in `file` (Pijul,
    /// which writes them into the file on a conflicting pull). A conflicted todo.txt would be read
    /// with its markers as items.
    pub fn is_conflicted(self, file: &Path) -> Result<bool, Error> {
        backend::is_conflicted(self, file)
    }

    /// Whether the repository holding `file` has a remote to sync with: an upstream branch for
    /// Git, any remote for Pijul.
    pub fn has_remote(self, file: &Path) -> Result<bool, Error> {
        backend::has_remote(self, file)
    }

    /// Commits the current content of `file`, and nothing else in its repository, worded by
    /// `change`. An untracked file is added first; an unchanged or ignored file commits nothing.
    pub fn commit(self, file: &Path, change: &Change) -> Result<(), Error> {
        self.commit_files(&[file], change)
    }

    /// Commits the current content of `files`, and nothing else in their repository, in one
    /// commit (Git) or change (Pijul) worded by `change`. Untracked files are added first, files
    /// the repository ignores are left out, and when none changed nothing is committed. Every
    /// file must exist and be in the first one's repository: a missing untracked file fails at
    /// `add` with Git and is taken for ignored by Pijul.
    pub fn commit_files(self, files: &[&Path], change: &Change) -> Result<(), Error> {
        backend::commit_files(self, files, &change.to_string())
    }

    /// Commits the removal of `files` from their repository, in one commit worded by `change`, and
    /// leaves the working directory alone. Files the repository does not track are left out, and
    /// when none is tracked nothing is committed. Every file must be in the first one's repository.
    /// Only the linked backend answers; on the executable backend it is `Unavailable`.
    pub fn commit_removal(self, files: &[&Path], change: &Change) -> Result<(), Error> {
        backend::commit_removal(self, files, &change.to_string())
    }

    /// Syncs the repository holding `file` with its remote: pulls, then pushes if the pull applied
    /// cleanly. Git rebases local commits onto the remote. A pull that leaves conflicts is
    /// `Conflict`, and so is a rebase or merge already stopped, even with every path resolved; rtm
    /// leaves them for the user. On the linked backend (Android and iOS), a conflict leaves the
    /// repository as it was, and a sync that would overwrite an uncommitted change fails.
    pub fn sync(self, file: &Path) -> Result<(), Error> {
        backend::sync(self, file)
    }

    /// Whether the branch of the repository holding `file` has commits that were never pushed:
    /// false with no commit, true with commits and no upstream commit as the last sync fetched
    /// it, else whether the branch is ahead of that upstream. Uses no network. Only the linked
    /// backend (Android and iOS) answers; on the executable backend it is `Unavailable`.
    pub fn has_unpushed(self, file: &Path) -> Result<bool, Error> {
        backend::has_unpushed(self, file)
    }

    /// Exit from a conflict that cannot be resolved by hand: pushes the branch to the branch
    /// `branch` on the upstream's remote, without force, and only when the remote reported that
    /// push as accepted, resets the clone to the upstream as the last sync fetched it. Any failure
    /// before that leaves the clone as it was; so does an uncommitted change in the way of the
    /// reset, which fails before anything is pushed. It does not fetch: the next sync brings
    /// anything newer. A repeat with the same `branch` after a stop between the push and the
    /// reset finishes the reset. Only the linked backend answers; on the executable backend it is
    /// `Unavailable`.
    pub fn set_aside(self, file: &Path, branch: &str) -> Result<(), Error> {
        backend::set_aside(self, file, branch)
    }

    /// Exit from a conflict: drops the commits never pushed and takes the remote's content.
    ///
    /// Git resets to the upstream as the last sync fetched it, without the network, credentials or
    /// a fetch: the next sync brings anything newer. The linked backend overwrites uncommitted
    /// changes in the paths that differ, and the next operation finishes a reset stopped half-way.
    /// The executable backend first ends a stopped rebase or merge, which for a rebase also drops
    /// changes made while it was stopped; the reset then keeps uncommitted changes in the paths
    /// it does not touch and fails when one is in its way.
    ///
    /// Pijul, on the executable backend only, keeps no record of what the remote has: it asks the
    /// remote for the changes it lacks (`push --dry-run`, which 1.0.0-beta.11 does not have),
    /// resets `file`, so give the conflicted one, and unrecords those changes. Unrecorded edits of
    /// other files stay, and one that depends on those changes fails the discard. A file added by
    /// them stays on disk, untracked. The linked backend answers `Unavailable` for Pijul.
    pub fn discard(self, file: &Path) -> Result<(), Error> {
        backend::discard(self, file)
    }
}

fn resolve(file: &Path) -> PathBuf {
    let Ok(resolved) = std::fs::canonicalize(file) else {
        return std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    };
    // Windows canonicalizes to a `\\?\C:\` path, which git does not accept as a working directory.
    match resolved.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) if plain.as_bytes().get(1) == Some(&b':') => PathBuf::from(plain),
        _ => resolved,
    }
}

/// Makes the `.gitconfig` in `dir` the only Git configuration read outside a clone, for the life
/// of the process. Call it before the first linked operation: a later call, or one with another
/// directory than an earlier call's, is refused. Only the linked backend (Android and iOS)
/// answers; on the executable backend it is `Unavailable`.
pub fn set_config_home(dir: &Path) -> Result<(), Error> {
    backend::set_config_home(dir)
}

/// The name and email that Git's configuration gives outside any clone; `None` when either is
/// missing or empty. Only the linked backend answers; on the executable backend it is
/// `Unavailable`.
pub fn default_identity() -> Result<Option<Identity>, Error> {
    backend::default_identity()
}

/// Writes the name and email into the `.gitconfig` of the directory given to `set_config_home`.
/// Refused without one, so that the user's own configuration is never written, and for a name or
/// email that no commit can carry (blank, or with angle brackets). Only the linked backend
/// answers; on the executable backend it is `Unavailable`.
pub fn set_default_identity(identity: &Identity) -> Result<(), Error> {
    backend::set_default_identity(identity)
}

/// Clones the Git repository at `url` into `dir`, which must not exist. `identity` is written into
/// the clone's configuration as the name and email of its commits. Without one nothing is written,
/// so the clone follows `default_identity`, and a clone is refused when there is no default. A
/// clone that fails leaves no directory behind. Takes no write lock. Asks the registered provider
/// for credentials and host keys, and refuses an address that carries a password. Only the linked
/// backend (Android and iOS) clones; on the executable backend it is `Unavailable`.
pub fn clone(url: &str, dir: &Path, identity: Option<&Identity>) -> Result<(), Error> {
    backend::clone(url, dir, identity)
}

/// The version control systems managing `file`: the markers found in the nearest directory, from
/// the file's own up to the filesystem root, that has any. Empty when the file is not versioned.
/// More than one means the directory is ambiguous and the caller has to choose. Symlinks are
/// resolved first, so a link into a repository counts as versioned.
pub fn detect(file: &Path) -> Vec<Vcs> {
    nearest(file).map(|(_, found)| found).unwrap_or_default()
}

/// What `check` found: whether, and through which VCS, a frontend syncs the file.
#[derive(Debug)]
pub enum Checked {
    /// Not synced, with nothing to tell the user: not in a repository, ignored by it, or missing
    /// and not tracked.
    NotVersioned,
    /// Not synced: not tracked, and the caller does not add it (`commit_changes` off).
    Untracked(Vcs),
    /// Not synced: a check failed, for example because the executable is not installed.
    Unavailable(Error),
    /// Synced through `vcs`. `state` is `Clean`, or, only with `commit_changes`, `Modified` or
    /// `Untracked`, which the caller commits before anything else.
    Sync {
        vcs: Vcs,
        state: State,
        remote: bool,
    },
}

/// Why `check` refuses the file: the user has to act before rtm commits to its repository.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refusal {
    /// The directory belongs to several VCSs and no choice picks one of them.
    Ambiguous(Vec<Vcs>),
    /// The choice is not the directory's VCS.
    NotChosen { found: Vcs, chosen: Vcs },
    /// Conflicts, or a rebase or merge stopped half-way (`Vcs::is_conflicted`), with the file's
    /// state: `Clean`, `Modified`, or, only with `commit_changes`, `Untracked`. Nothing can be
    /// committed, so a caller may use an untracked file without sync instead (rtmapp does).
    Conflicted(State),
    /// Changes rtm did not commit, without `commit_changes`.
    Modified,
}

/// The repository check every frontend runs before it commits to the repository holding `file`
/// (the check on open). `choice` picks the VCS in a directory used by
/// several. With `commit_changes` the caller commits outside changes, and adds an untracked file,
/// before anything else; without it outside changes are refused and an untracked file is not
/// synced. Commits nothing itself. On the linked backend it may rewrite the file (see `Vcs`), so
/// the caller reads the file after `check`, not before.
pub fn check(file: &Path, choice: Option<Vcs>, commit_changes: bool) -> Result<Checked, Refusal> {
    let found = detect(file);
    let vcs = match (found.as_slice(), choice) {
        ([], _) => return Ok(Checked::NotVersioned),
        ([only], None) => *only,
        (found, Some(chosen)) if found.contains(&chosen) => chosen,
        ([only], Some(chosen)) => {
            return Err(Refusal::NotChosen {
                found: *only,
                chosen,
            });
        }
        (several, _) => return Err(Refusal::Ambiguous(several.to_vec())),
    };
    let state = if file.exists() {
        vcs.state(file)
    } else {
        // A missing file's state cannot be told reliably (Git calls a deleted tracked file
        // modified, and committing that would delete every item): synced when tracked.
        vcs.is_tracked(file).map(|tracked| {
            if tracked {
                State::Clean
            } else {
                State::Ignored
            }
        })
    };
    let state = match state {
        Ok(State::Ignored) => return Ok(Checked::NotVersioned),
        Ok(State::Untracked) if !commit_changes => return Ok(Checked::Untracked(vcs)),
        Ok(state) => state,
        Err(e) => return Ok(Checked::Unavailable(e)),
    };
    // Before the outside changes: during a stopped rebase the file counts as modified, and a
    // commit then would land in the middle of the rebase.
    match vcs.is_conflicted(file) {
        Ok(false) => {}
        Ok(true) => return Err(Refusal::Conflicted(state)),
        Err(e) => return Ok(Checked::Unavailable(e)),
    }
    if state == State::Modified && !commit_changes {
        return Err(Refusal::Modified);
    }
    Ok(Checked::Sync {
        vcs,
        state,
        remote: vcs.has_remote(file).unwrap_or(false),
    })
}

/// The repository's directory: the nearest directory, from the file's own up, that holds a
/// marker, as `detect` finds it. `None` when the file is not versioned. Runs no executables.
pub fn root(file: &Path) -> Option<PathBuf> {
    nearest(file).map(|(dir, _)| dir)
}

/// What a write of `file` locks (`todotxt::WriteLock`): its repository's directory, as `root`
/// finds it, when it is in one, else the file itself. A pull rewrites every file of a repository,
/// so locking only the file could not keep another process's pull out of a write. Markers only, so
/// every rtm process computes the same path, whether or not it syncs the file.
pub fn lock_target(file: &Path) -> PathBuf {
    root(file).unwrap_or_else(|| file.to_path_buf())
}

fn nearest(file: &Path) -> Option<(PathBuf, Vec<Vcs>)> {
    let file = resolve(file);
    file.parent()?.ancestors().find_map(|d| {
        // `exists`, not `is_dir`: `.git` is a file in linked worktrees and submodules.
        let found: Vec<_> = Vcs::ALL
            .into_iter()
            .filter(|vcs| d.join(vcs.marker()).exists())
            .collect();
        (!found.is_empty()).then(|| (d.to_path_buf(), found))
    })
}

#[cfg(test)]
#[path = "tests/lib_detect_tests.rs"]
mod detect_tests;

#[cfg(test)]
#[path = "tests/lib_lock_tests.rs"]
mod lock_tests;
