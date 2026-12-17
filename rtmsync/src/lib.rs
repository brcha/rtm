//! Synchronisation of a todo.txt file through the version control system it lives in.

use std::path::{Path, PathBuf};
use std::process::ExitStatus;

mod executable;

/// A failure to run a version control system's executable.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The executable could not be started; `NotFound` means it is not in `PATH`.
    #[error("cannot run {program}")]
    Spawn {
        program: &'static str,
        #[source]
        source: std::io::Error,
    },
    #[error("{program} failed ({status}): {stderr}")]
    Failed {
        program: &'static str,
        status: ExitStatus,
        stderr: String,
    },
    /// The pull left the repository conflicted; the user resolves it by hand before syncing again.
    #[error("the repository has conflicts to resolve by hand")]
    Conflict,
    /// A network call ran too long and was killed.
    #[error("{program} timed out")]
    Timeout { program: &'static str },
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
        executable::is_tracked(self, file)
    }

    /// The state of `file` in its repository. A missing file is not classified reliably: Git
    /// reports a deleted tracked file as `Modified`, Pijul a missing untracked one as `Ignored`.
    pub fn state(self, file: &Path) -> Result<State, Error> {
        executable::state(self, file)
    }

    /// Whether the repository holding `file` is in a state rtm must leave to the user: unmerged
    /// paths or a rebase or merge stopped half-way (Git), or conflict markers in `file` (Pijul,
    /// which writes them into the file on a conflicting pull). A conflicted todo.txt would be read
    /// with its markers as items.
    pub fn is_conflicted(self, file: &Path) -> Result<bool, Error> {
        executable::is_conflicted(self, file)
    }

    /// Whether the repository holding `file` has a remote to sync with: an upstream branch for
    /// Git, any remote for Pijul.
    pub fn has_remote(self, file: &Path) -> Result<bool, Error> {
        executable::has_remote(self, file)
    }

    /// Commits the current content of `file`, and nothing else in its repository, with `message`.
    /// An untracked file is added first; an unchanged or ignored file commits nothing.
    pub fn commit(self, file: &Path, message: &str) -> Result<(), Error> {
        self.commit_files(&[file], message)
    }

    /// Commits the current content of `files`, and nothing else in their repository, in one
    /// commit (Git) or change (Pijul) with `message`. Untracked files are added first, files the
    /// repository ignores are left out, and when none changed nothing is committed. Every file
    /// must exist and be in the first one's repository: a missing untracked file fails at `add`
    /// with Git and is taken for ignored by Pijul.
    pub fn commit_files(self, files: &[&Path], message: &str) -> Result<(), Error> {
        executable::commit_files(self, files, message)
    }

    /// Syncs the repository holding `file` with its remote: pulls, then pushes if the pull applied
    /// cleanly. Git rebases local commits onto the remote. A pull that leaves conflicts is
    /// `Conflict`, and so is a rebase or merge already stopped, even with every path resolved; rtm
    /// leaves them for the user.
    pub fn sync(self, file: &Path) -> Result<(), Error> {
        executable::sync(self, file)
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
/// synced. Commits nothing itself.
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
