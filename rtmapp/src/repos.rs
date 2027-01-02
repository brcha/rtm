//! Setting up and removing a repository that the app clones itself: the setup form's state, the
//! rules for a repository's name and the thread for the repository work that no open file's worker
//! does.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use rtmsync::{Change, HostKey, Identity, Vcs};
use todotxt::LockDir;

use crate::app::try_lock_briefly;
use crate::creds::Secret;
use crate::files;
use crate::leave::{Leave, Running};
use crate::sync::{Failure, Handles};

/// The setup form, from its opening until its clone succeeded or it is cancelled.
#[derive(Debug, Default)]
pub struct SetupForm {
    pub address: String,
    pub name: String,
    /// The name was typed, so the address no longer suggests one.
    pub name_edited: bool,
    /// Commit in this repository as another identity than the default one.
    pub other_identity: bool,
    pub identity_name: String,
    pub identity_email: String,
    /// Why the last try failed.
    pub error: Option<String>,
    pub cloning: bool,
    /// The repository is listed already and is cloned again: its name stays.
    pub again: bool,
    /// The host key the last clone met and the app does not trust.
    pub host_key: Option<HostKey>,
    /// For an `https://` address, with the token: the user name, when the host wants one.
    pub user: String,
    pub token: Secret,
}

impl SetupForm {
    /// The form for the listed repository `name`, whose clone is missing.
    pub fn again(name: String, url: String) -> SetupForm {
        SetupForm {
            address: url,
            name,
            name_edited: true,
            again: true,
            ..SetupForm::default()
        }
    }

    /// The clone the form asks for, into a directory of `repos_dir`, or why there can be none.
    /// `taken` holds the names of the listed repositories, `has_default` says whether there is a
    /// default identity and `own_identity` whether the app keeps it.
    pub fn task(
        &self,
        repos_dir: &Path,
        taken: &[&str],
        has_default: bool,
        own_identity: bool,
    ) -> Result<Task, String> {
        let url = self.address.trim().to_owned();
        if url.is_empty() {
            return Err("Enter the repository's address.".to_owned());
        }
        let taken: Vec<&str> = (taken.iter().copied())
            .filter(|taken| !(self.again && *taken == self.name))
            .collect();
        let name = new_name(&self.name, &taken)?;
        let typed = if has_default && !self.other_identity {
            None
        } else {
            let typed = Identity {
                name: self.identity_name.trim().to_owned(),
                email: self.identity_email.trim().to_owned(),
            };
            if typed.name.is_empty() || typed.email.is_empty() {
                return Err("Enter a name and an email for the commits.".to_owned());
            }
            Some(typed)
        };
        // Where the app keeps the default and there is none yet, the typed identity becomes it;
        // otherwise the clone carries the typed one.
        let (make_default, identity) = if own_identity && !has_default {
            (typed, None)
        } else {
            (None, typed)
        };
        Ok(Task::Clone {
            dir: repos_dir.join(&name),
            name,
            url,
            make_default,
            identity,
        })
    }
}

/// The repository name for what was typed, or why it cannot be one: it names a directory.
pub fn new_name(typed: &str, taken: &[&str]) -> Result<String, String> {
    let name = typed.trim();
    if name.is_empty() {
        return Err("Enter a name for the repository.".to_owned());
    }
    if name.contains(['/', '\\']) {
        return Err("A repository name cannot contain / or \\.".to_owned());
    }
    if name.starts_with('.') {
        return Err("A repository name cannot start with a dot.".to_owned());
    }
    if taken.contains(&name) {
        return Err("There is a repository of that name already.".to_owned());
    }
    Ok(name.to_owned())
}

/// The name an address suggests: its last part without `.git`, empty when nothing is left.
pub fn name_from(address: &str) -> String {
    let address = address.trim().trim_end_matches('/');
    let last = address.rsplit(['/', ':']).next().unwrap_or_default();
    last.strip_suffix(".git").unwrap_or(last).to_owned()
}

pub enum Task {
    ReadIdentity,
    WriteIdentity(Identity),
    Clone {
        name: String,
        url: String,
        dir: PathBuf,
        /// Written as the default identity before the clone.
        make_default: Option<Identity>,
        /// Written into the clone.
        identity: Option<Identity>,
    },
    /// Asks whether the clone in `dir` holds commits that were never pushed.
    CheckUnpushed {
        name: String,
        dir: PathBuf,
    },
    /// Deletes the clone in `dir`.
    Remove {
        name: String,
        dir: PathBuf,
    },
    /// Removes the file `file` of the clone in `dir`, and its archive.
    RemoveFile {
        name: String,
        dir: PathBuf,
        file: String,
        /// Why the removal is not synced, when it must not be.
        not_synced: Option<String>,
    },
    /// Discards the local commits of the repository in `dir`, the one `file` is in.
    Discard {
        dir: PathBuf,
        vcs: Vcs,
        file: PathBuf,
    },
}

pub enum Answer {
    /// The default identity, as read or as just written.
    Identity(Option<Identity>),
    /// Why a new default identity was not written; the one in force follows.
    IdentityNotSaved(String),
    Cloned {
        name: String,
        url: String,
        result: Result<(), Failure>,
    },
    Unpushed {
        name: String,
        result: Result<bool, String>,
    },
    Removed {
        name: String,
        result: Result<(), String>,
    },
    FileRemoved {
        name: String,
        file: String,
        /// `Ok` when the files are gone, with why the sync after that failed, if it did.
        result: Result<Option<Failure>, String>,
    },
    Discarded {
        dir: PathBuf,
        result: Result<(), String>,
    },
}

/// The one thread that runs the tasks, in order, so the UI thread never waits for libgit2.
pub struct Background {
    /// Each task is counted in `leave` until its answer is sent.
    tasks: Sender<(Task, Running)>,
    leave: Arc<Leave>,
    answers: Receiver<Answer>,
}

impl Background {
    /// Starts the thread. It asks for a repaint after each task, so the app picks the answers up
    /// without waiting for input.
    pub fn start(handles: Handles) -> Background {
        let Handles { ctx, locks, leave } = handles;
        let (tasks, task_rx) = mpsc::channel::<(Task, Running)>();
        let (answer_tx, answers) = mpsc::channel();
        std::thread::spawn(move || {
            // `_running` lasts until the end of its turn, after the answer is sent.
            for (task, _running) in task_rx {
                run(task, &locks, &answer_tx);
                ctx.request_repaint();
            }
        });
        Background {
            tasks,
            leave,
            answers,
        }
    }

    pub fn queue(&self, task: Task) {
        let _ = self.tasks.send((task, self.leave.running()));
    }

    /// The answers that arrived since the last call.
    pub fn poll(&self) -> Vec<Answer> {
        self.answers.try_iter().collect()
    }
}

fn run(task: Task, locks: &LockDir, answers: &Sender<Answer>) {
    let answer = match task {
        Task::ReadIdentity => read_identity(),
        Task::WriteIdentity(identity) => match rtmsync::set_default_identity(&identity) {
            Ok(()) => Answer::Identity(Some(identity)),
            Err(e) => {
                let _ = answers.send(Answer::IdentityNotSaved(e.to_string()));
                read_identity()
            }
        },
        Task::Clone {
            name,
            url,
            dir,
            make_default,
            identity,
        } => {
            let written = make_default.map_or(Ok(()), |default| {
                rtmsync::set_default_identity(&default)?;
                let _ = answers.send(Answer::Identity(Some(default)));
                Ok(())
            });
            let result = written
                .and_then(|()| rtmsync::clone(&url, &dir, identity.as_ref()))
                .map_err(Failure::from);
            Answer::Cloned { name, url, result }
        }
        Task::CheckUnpushed { name, dir } => {
            let result = locked(locks, &dir, || {
                (Vcs::Git.has_unpushed(&dir.join(ANY_FILE))).map_err(|e| e.to_string())
            });
            Answer::Unpushed { name, result }
        }
        Task::Remove { name, dir } => Answer::Removed {
            name,
            result: remove_clone(locks, &dir),
        },
        Task::RemoveFile {
            name,
            dir,
            file,
            not_synced,
        } => {
            let result = remove_file(locks, &dir, &file, not_synced);
            Answer::FileRemoved { name, file, result }
        }
        Task::Discard { dir, vcs, file } => {
            let result = locked(locks, &dir, || {
                vcs.discard(&file).map_err(|e| e.to_string())
            });
            Answer::Discarded { dir, result }
        }
    };
    let _ = answers.send(answer);
}

/// A path in a clone, which need not exist: the library finds a repository by one of its files.
const ANY_FILE: &str = "todo.txt";

/// Runs `work` under the write lock on the clone in `dir`, which every writer of its files takes.
fn locked<T>(
    locks: &LockDir,
    dir: &Path,
    work: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let _lock = locks
        .acquire(&rtmsync::lock_target(&dir.join(ANY_FILE)))
        .map_err(|e| format!("Cannot lock {}: {e}", dir.display()))?;
    work()
}

/// Deletes the clone in `dir`, a link never. A clone that is not there is removed already.
fn remove_clone(locks: &LockDir, dir: &Path) -> Result<(), String> {
    // A missing directory cannot be locked.
    if let Err(e) = std::fs::symlink_metadata(dir)
        && e.kind() == std::io::ErrorKind::NotFound
    {
        return Ok(());
    }
    locked(locks, dir, || {
        todotxt::refuse_symlink(dir).map_err(|e| e.to_string())?;
        std::fs::remove_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))
    })
}

/// Removes the file `file` of the clone in `dir`, and its archive, and syncs the clone once, unless
/// `not_synced` says why not. The removal is committed before the files are deleted, so a failure
/// in between never leaves a deletion that is not committed. The paths are built from the names,
/// never from a resolved path.
fn remove_file(
    locks: &LockDir,
    dir: &Path,
    file: &str,
    not_synced: Option<String>,
) -> Result<Option<Failure>, String> {
    let (path, archive) = (dir.join(file), files::archive_of(dir, file));
    todotxt::refuse_symlink(&path).map_err(|e| e.to_string())?;
    // Held until after the push.
    let _lock = match try_lock_briefly(locks, &rtmsync::lock_target(&path)) {
        Ok(Some(lock)) => lock,
        Ok(None) => return Err(format!("{file} is in use by another rtm program.")),
        Err(e) => return Err(format!("Cannot lock {}: {e}", path.display())),
    };
    Vcs::Git
        .commit_removal(&[&path, &archive], &Change::Remove(path.clone()))
        .map_err(|e| format!("Could not remove {file}: {e}"))?;
    files::delete(dir, file)?;
    let synced = Vcs::Git.has_remote(&path).and_then(|remote| {
        if !remote {
            return Ok(None);
        }
        match not_synced {
            Some(why) => Ok(Some(Failure::Other(why))),
            None => Vcs::Git.sync(&path).map(|()| None),
        }
    });
    Ok(synced.unwrap_or_else(|e| Some(e.into())))
}

fn read_identity() -> Answer {
    Answer::Identity(rtmsync::default_identity().unwrap_or_else(|e| {
        log::info!("No default identity: {e}");
        None
    }))
}

#[cfg(test)]
#[path = "tests/repos_name_tests.rs"]
mod name_tests;
