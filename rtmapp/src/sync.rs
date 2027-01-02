//! Sync of the open todo.txt through its Git or Pijul repository, with the rules of
//! `rtmsync::check`, as rtmcli: outside changes and an untracked file are asked about first, an
//! ignored file never syncs, a conflicted repository is not opened, a repository without a remote
//! is committed to without pulling or pushing. Every git or pijul call, the check on open included, runs on its
//! repository's worker thread, one per repository and VCS, so calls in one repository never overlap
//! each other; the app writes a file only while its repository's worker is idle, so they
//! never overlap a save either.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui;
use rtmsync::{Change, Checked, HostKey, Refusal, State, Vcs};
use todotxt::LockDir;

use crate::config::AppConfig;
use crate::leave::{Leave, Running};

pub struct Repo {
    vcs: Vcs,
    /// The repository's directory (`rtmsync::root`).
    root: PathBuf,
    file: PathBuf,
    remote: bool,
}

/// A repository's directory and VCS: one worker each, as two files in a directory holding both
/// may choose differently (the choice is per file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoKey {
    pub root: PathBuf,
    pub vcs: Vcs,
}

/// Where a file syncs, from the config and the repository markers alone: no executables run.
pub enum Place {
    /// Sync is off, or the file is not in a repository.
    NoSync,
    /// The directory belongs to several VCSs and the config names none of them for the file.
    Ambiguous(Vec<Vcs>),
    /// The repository; its worker checks the file (`check`).
    Repo(RepoKey),
}

/// What the check on open found.
pub enum Found {
    /// The file is ignored (or untracked in a conflicted repository).
    NoSync,
    Repo(Repo),
    /// The file has changes rtm did not commit, or is not tracked yet: ask before committing.
    Ask(Repo, Question),
    /// Unmerged paths, a stopped rebase or merge, or Pijul conflict markers.
    Conflicted,
    /// A check failed, for example because `git` is not installed.
    Unavailable(String),
}

/// What to ask about a file before it syncs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    Modified,
    Untracked,
}

/// The VCS the config names for `file` (`"git"`, `"pijul"`, any case). Anything else is no
/// choice.
pub fn chosen(config: &AppConfig, file: &Path) -> Option<Vcs> {
    match config
        .entry(file)?
        .vcs
        .as_deref()?
        .to_ascii_lowercase()
        .as_str()
    {
        "git" => Some(Vcs::Git),
        "pijul" => Some(Vcs::Pijul),
        _ => None,
    }
}

/// Where `file` syncs under `config`. Runs no executables, so it is quick enough for the UI
/// thread; the git or pijul part is `check`, which runs on the repository's worker.
pub fn place(file: &Path, config: &AppConfig) -> Place {
    if !config.sync {
        return Place::NoSync;
    }
    let Some(root) = rtmsync::root(file) else {
        return Place::NoSync;
    };
    let found = rtmsync::detect(file);
    match found.as_slice() {
        [] => Place::NoSync,
        [only] => Place::Repo(RepoKey { root, vcs: *only }),
        several => match chosen(config, file).filter(|vcs| several.contains(vcs)) {
            Some(vcs) => Place::Repo(RepoKey { root, vcs }),
            None => Place::Ambiguous(found),
        },
    }
}

/// The check on open of `file` in the repository at `root`: its state, the
/// repository's conflicts and whether it has a remote.
pub fn check(vcs: Vcs, root: PathBuf, file: &Path) -> Found {
    // With `commit_changes`, as the app asks to commit outside changes and to add the file.
    let (vcs, state, remote) = match rtmsync::check(file, Some(vcs), true) {
        Ok(Checked::Sync { vcs, state, remote }) => (vcs, state, remote),
        Ok(Checked::NotVersioned) => return Found::NoSync,
        Ok(Checked::Unavailable(e)) => return Found::Unavailable(e.to_string()),
        // Nothing can be committed into the repository, so an untracked file opens as before.
        Err(Refusal::Conflicted(State::Untracked)) => return Found::NoSync,
        Err(Refusal::Conflicted(_)) => return Found::Conflicted,
        // `Untracked` and `Modified` never come with `commit_changes`; the choice refusals only
        // when the markers changed since `place`.
        Ok(Checked::Untracked(_))
        | Err(Refusal::Ambiguous(_) | Refusal::NotChosen { .. } | Refusal::Modified) => {
            return Found::NoSync;
        }
    };
    let repo = Repo {
        vcs,
        root,
        file: file.to_path_buf(),
        remote,
    };
    match state {
        State::Modified => Found::Ask(repo, Question::Modified),
        State::Untracked => Found::Ask(repo, Question::Untracked),
        State::Clean | State::Ignored => Found::Repo(repo),
    }
}

/// What the app shares with its Git threads, each of which gets a clone.
#[derive(Clone)]
pub struct Handles {
    /// Asked to repaint, so the app picks a result up without waiting for input.
    pub ctx: egui::Context,
    /// Where every write lock lives.
    pub locks: LockDir,
    /// Counts the threads' jobs, and carries the request that the app is being left.
    pub leave: Arc<Leave>,
}

enum Job {
    /// The check on open, run here so it never meets a pull of the same repository half-way.
    Check { root: PathBuf, file: PathBuf },
    /// `files`: the todo file first, then any other file of the same change (its archive).
    /// `lock`: the write lock the app took for the write being committed; the worker takes it
    /// itself when there is none, unless `unlocked`: the write was made without the lock, so the
    /// commit is too, as waiting for it could keep the next change from being written.
    Commit {
        files: Vec<PathBuf>,
        change: Box<Change>,
        lock: Option<todotxt::WriteLock>,
        unlocked: bool,
    },
    /// The state of the archive of the todo file `file`, before archiving to it.
    ArchiveState { file: PathBuf, archive: PathBuf },
    /// Pull and push; the files are the repository's open ones, whose changes are reported.
    Sync(Vec<PathBuf>),
}

/// Why an operation that reaches a remote failed, by the cases the app can tell apart. It prints
/// what the error printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    NoCredentials,
    Refused,
    HostKey(HostKey),
    Certificate(String),
    Other(String),
}

impl From<rtmsync::Error> for Failure {
    fn from(error: rtmsync::Error) -> Failure {
        match error {
            rtmsync::Error::CredentialsMissing => Failure::NoCredentials,
            rtmsync::Error::CredentialsRefused => Failure::Refused,
            rtmsync::Error::UntrustedHostKey(key) => Failure::HostKey(key),
            rtmsync::Error::Certificate(cause) => Failure::Certificate(cause.to_string()),
            other => Failure::Other(other.to_string()),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::NoCredentials => fmt::Display::fmt(&rtmsync::Error::CredentialsMissing, f),
            Failure::Refused => fmt::Display::fmt(&rtmsync::Error::CredentialsRefused, f),
            Failure::HostKey(key) => {
                fmt::Display::fmt(&rtmsync::Error::UntrustedHostKey(key.clone()), f)
            }
            Failure::Certificate(text) | Failure::Other(text) => f.write_str(text),
        }
    }
}

pub enum Done {
    /// The check on open of `file`.
    Checked {
        file: PathBuf,
        found: Found,
    },
    Committed,
    /// The state of the archive of `file`; `None` when it is missing (its state cannot be told
    /// reliably) or could not be read.
    ArchiveState {
        file: PathBuf,
        state: Option<State>,
    },
    /// Synced (nothing to do without a remote). `changed`: the files that differ from before the
    /// job.
    Synced {
        changed: Vec<PathBuf>,
    },
    /// The pull or push failed (offline, timeout, rejected push); local commits wait for the next.
    /// `changed`: the files the pull changed before the push failed.
    NotSynced {
        failure: Failure,
        changed: Vec<PathBuf>,
    },
    /// The repository now has conflicts to resolve by hand.
    Conflict,
    /// The commit of `file` failed; the file is saved.
    NotCommitted {
        file: PathBuf,
        error: String,
    },
}

/// The worker thread of one repository and its queues.
pub struct Worker {
    /// Each job is counted in `leave` until its result is sent.
    jobs: Sender<(Job, Running)>,
    leave: Arc<Leave>,
    results: Receiver<(bool, Done)>,
    /// Jobs sent and not yet reported back through `poll` or `next`: a finished job whose result
    /// was not handled still counts, so the app never writes the file over an unhandled pull.
    pending: usize,
    syncs_pending: usize,
    /// Commits sent and not yet reported back, counted apart from syncs: on exit a commit gets
    /// `SAVE_TIMEOUT` even when the last sync is queued on the same worker.
    commits_pending: usize,
    /// Whether the repository has a remote, as a check on open found; without one there is
    /// nothing to sync.
    remote: bool,
}

impl Worker {
    /// Starts the worker for a repository of `vcs`. It asks for a repaint after each job. It has
    /// no remote until a check on open finds one (`found_remote`).
    pub fn start(vcs: Vcs, handles: Handles) -> Worker {
        let Handles { ctx, locks, leave } = handles;
        let (jobs, job_rx) = mpsc::channel::<(Job, Running)>();
        let (result_tx, results) = mpsc::channel();
        std::thread::spawn(move || {
            // `_running` lasts until the end of its turn, after the result is sent.
            for (job, _running) in job_rx {
                let sync = matches!(job, Job::Sync(_));
                let done = match job {
                    Job::Check { root, file } => {
                        // Another rtm process between its save and its commit would look like
                        // an outside change; its lock is held until it has committed.
                        let _lock = locks.acquire(&rtmsync::lock_target(&file));
                        Done::Checked {
                            found: check(vcs, root, &file),
                            file,
                        }
                    }
                    Job::Commit {
                        files,
                        change,
                        lock,
                        unlocked,
                    } => {
                        let file = files[0].clone();
                        // Held until the commit is done, then released.
                        let lock = lock.or_else(|| {
                            (!unlocked)
                                .then(|| locks.acquire(&rtmsync::lock_target(&file)))
                                .and_then(Result::ok)
                        });
                        let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
                        let committed = vcs.commit_files(&paths, &change);
                        drop(lock);
                        match committed {
                            Ok(()) => Done::Committed,
                            Err(e) => Done::NotCommitted {
                                file,
                                error: e.to_string(),
                            },
                        }
                    }
                    Job::ArchiveState { file, archive } => {
                        let _lock = locks.acquire(&rtmsync::lock_target(&file));
                        let state = archive.exists().then(|| vcs.state(&archive));
                        Done::ArchiveState {
                            file,
                            state: match state {
                                Some(Ok(state)) => Some(state),
                                Some(Err(e)) => {
                                    log::warn!("Cannot check {}: {e}", archive.display());
                                    None
                                }
                                None => None,
                            },
                        }
                    }
                    Job::Sync(files) => sync_files(vcs, &files, &locks),
                };
                if result_tx.send((sync, done)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Worker {
            jobs,
            leave,
            results,
            pending: 0,
            syncs_pending: 0,
            commits_pending: 0,
            remote: false,
        }
    }

    /// False when the thread is gone.
    fn send(&self, job: Job) -> bool {
        self.jobs.send((job, self.leave.running())).is_ok()
    }

    pub fn check(&mut self, root: PathBuf, file: PathBuf) {
        if self.send(Job::Check { root, file }) {
            self.pending += 1;
        }
    }

    /// Queues a check of the state of `archive`, the archive of the todo file `file`.
    pub fn archive_state(&mut self, file: PathBuf, archive: PathBuf) {
        if self.send(Job::ArchiveState { file, archive }) {
            self.pending += 1;
        }
    }

    pub fn found_remote(&mut self, remote: bool) {
        self.remote |= remote;
    }

    /// Queues one commit of the saved `files` (the todo file first) worded by `change`. Local only:
    /// the next sync pushes it. `lock` is the write lock taken for the write, released once the
    /// commit is done; without one the worker takes it, unless `unlocked` says the write was made
    /// without it.
    pub fn commit(
        &mut self,
        files: Vec<PathBuf>,
        change: Change,
        lock: Option<todotxt::WriteLock>,
        unlocked: bool,
    ) {
        if self.send(Job::Commit {
            files,
            change: Box::new(change),
            lock,
            unlocked,
        }) {
            self.pending += 1;
            self.commits_pending += 1;
        }
    }

    /// Queues a pull and push that reports which of `files` it changed, unless one is already
    /// waiting or there is no remote.
    pub fn sync(&mut self, files: Vec<PathBuf>) {
        if self.remote && self.syncs_pending == 0 && self.send(Job::Sync(files)) {
            self.pending += 1;
            self.syncs_pending += 1;
        }
    }

    pub fn busy(&self) -> bool {
        self.pending > 0
    }

    pub fn has_remote(&self) -> bool {
        self.remote
    }

    pub fn syncing(&self) -> bool {
        self.syncs_pending > 0
    }

    pub fn committing(&self) -> bool {
        self.commits_pending > 0
    }

    /// The results of the jobs finished since the last call.
    pub fn poll(&mut self) -> Vec<Done> {
        let mut done = Vec::new();
        while let Ok(result) = self.results.try_recv() {
            done.push(self.received(result));
        }
        done
    }

    fn received(&mut self, (sync, done): (bool, Done)) -> Done {
        self.pending -= 1;
        if sync {
            self.syncs_pending -= 1;
        }
        // Only a commit job reports these.
        if matches!(done, Done::Committed | Done::NotCommitted { .. }) {
            self.commits_pending -= 1;
        }
        done
    }
}

impl Repo {
    pub fn vcs(&self) -> Vcs {
        self.vcs
    }

    pub fn remote(&self) -> bool {
        self.remote
    }

    pub fn key(&self) -> RepoKey {
        RepoKey {
            root: self.root.clone(),
            vcs: self.vcs,
        }
    }

    /// The change that commits what `question` asked about.
    pub fn outside_change(&self, question: Question) -> Change {
        match question {
            Question::Modified => Change::OutsideChanges,
            Question::Untracked => Change::Track(self.file.clone()),
        }
    }
}

/// Pulls and pushes (queued only when the repository has a remote). The pull is for the whole
/// repository; each of `files` is then checked for conflicts (Pijul writes its markers into the
/// files) and compared with what it held before.
fn sync_files(vcs: Vcs, files: &[PathBuf], locks: &LockDir) -> Done {
    let Some(first) = files.first() else {
        return Done::Synced {
            changed: Vec::new(),
        };
    };
    // A pull rewrites the repository's files: no other rtm process may be writing one meanwhile.
    let _lock = locks.acquire(&rtmsync::lock_target(first));
    let before: Vec<_> = files.iter().map(|file| std::fs::read(file).ok()).collect();
    let result = vcs.sync(first);
    if matches!(result, Err(rtmsync::Error::Conflict))
        || files
            .iter()
            .any(|file| vcs.is_conflicted(file).unwrap_or(false))
    {
        return Done::Conflict;
    }
    let changed = files
        .iter()
        .zip(before)
        .filter(|(file, before)| std::fs::read(file).ok() != *before)
        .map(|(file, _)| file.clone())
        .collect();
    match result {
        Ok(()) => Done::Synced { changed },
        Err(e) => Done::NotSynced {
            failure: e.into(),
            changed,
        },
    }
}

#[cfg(test)]
#[path = "tests/sync_failure_tests.rs"]
mod failure_tests;

#[cfg(test)]
#[path = "tests/sync_running_tests.rs"]
mod running_tests;
