//! Drives Git through git2 (libgit2), linked into the program. Pijul is not supported.

use std::path::{Path, PathBuf};

use git2::build::CheckoutBuilder;
use git2::{
    ErrorCode, Index, Oid, PushOptions, RebaseOptions, RemoteCallbacks, Repository,
    RepositoryState, Status,
};

use crate::{Error, State, Vcs, resolve, root};

/// A failure of the linked backend: libgit2's, or a refusal of its own.
#[derive(Debug, thiserror::Error)]
enum LinkedError {
    /// Printed as libgit2's message alone; git2's own `Display` adds the class and code.
    #[error("{}", .0.message())]
    Git(#[from] git2::Error),
    #[error("{0}")]
    Refused(String),
    #[error("the repository has conflicts to resolve by hand")]
    Conflict,
    #[error("Pijul is not supported on this platform")]
    Pijul,
}

impl From<LinkedError> for Error {
    fn from(e: LinkedError) -> Self {
        match e {
            LinkedError::Conflict => Error::Conflict,
            LinkedError::Pijul => Error::Unavailable(Box::new(e)),
            LinkedError::Git(_) | LinkedError::Refused(_) => Error::Failed(Box::new(e)),
        }
    }
}

fn refused(text: &str) -> LinkedError {
    LinkedError::Refused(text.to_owned())
}

/// Runs `operation` on the Git repository holding `file`, with the file's path inside it.
fn with_repository<T>(
    vcs: Vcs,
    file: &Path,
    operation: impl FnOnce(&Repository, &Path) -> Result<T, LinkedError>,
) -> Result<T, Error> {
    let run = || {
        if vcs == Vcs::Pijul {
            return Err(LinkedError::Pijul);
        }
        let repository = open(file)?;
        let path = relative(&repository, file)?;
        operation(&repository, &path)
    };
    run().map_err(Error::from)
}

/// Opens the repository at the directory `root` finds, without searching further up: a search
/// could pass a broken `.git` and reach an outer repository.
fn open(file: &Path) -> Result<Repository, LinkedError> {
    let dir = root(file).ok_or_else(|| refused("the file is not in a repository"))?;
    Ok(Repository::open(dir)?)
}

/// `file`'s path inside the working directory of `repository`.
fn relative(repository: &Repository, file: &Path) -> Result<PathBuf, LinkedError> {
    let workdir = repository
        .workdir()
        .ok_or_else(|| refused("the repository has no working directory"))?;
    // A missing file cannot be canonicalised, so its directory is, as libgit2 reports the
    // working directory canonical.
    let file = match (file.exists(), file.parent(), file.file_name()) {
        (false, Some(dir), Some(name)) => resolve(dir).join(name),
        _ => resolve(file),
    };
    file.strip_prefix(resolve(workdir))
        .map(Path::to_path_buf)
        .map_err(|_| {
            LinkedError::Refused(format!(
                "{} is not in the repository's working directory",
                file.display()
            ))
        })
}

pub(crate) fn is_tracked(vcs: Vcs, file: &Path) -> Result<bool, Error> {
    with_repository(vcs, file, |repository, path| {
        Ok(tracked(&repository.index()?, path))
    })
}

/// Whether the index has an entry for `path`, at any stage: a conflicted path has none at stage 0.
fn tracked(index: &Index, path: &Path) -> bool {
    (0..=3).any(|stage| index.get_path(path, stage).is_some())
}

pub(crate) fn state(vcs: Vcs, file: &Path) -> Result<State, Error> {
    with_repository(vcs, file, file_state)
}

fn file_state(repository: &Repository, path: &Path) -> Result<State, LinkedError> {
    let status = repository.status_file(path)?;
    Ok(if status.contains(Status::IGNORED) {
        State::Ignored
    } else if status == Status::WT_NEW {
        State::Untracked
    } else if status.is_empty() {
        State::Clean
    } else {
        State::Modified
    })
}

pub(crate) fn is_conflicted(vcs: Vcs, file: &Path) -> Result<bool, Error> {
    with_repository(vcs, file, |repository, _| conflicted(repository))
}

/// Unmerged paths, or a merge, rebase or `am` stopped half-way.
fn conflicted(repository: &Repository) -> Result<bool, LinkedError> {
    Ok(repository.index()?.has_conflicts()
        || matches!(
            repository.state(),
            RepositoryState::Merge
                | RepositoryState::Rebase
                | RepositoryState::RebaseInteractive
                | RepositoryState::RebaseMerge
                | RepositoryState::ApplyMailbox
                | RepositoryState::ApplyMailboxOrRebase
        ))
}

pub(crate) fn has_remote(vcs: Vcs, file: &Path) -> Result<bool, Error> {
    with_repository(vcs, file, |repository, _| {
        let head = match repository.head() {
            Ok(head) if head.is_branch() => head,
            Ok(_) => return Ok(false),
            Err(e) if e.code() == ErrorCode::UnbornBranch => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        let Ok(name) = head.name() else {
            return Ok(false);
        };
        match repository.branch_upstream_name(name) {
            Ok(upstream) => Ok(upstream
                .as_str()
                .is_ok_and(|upstream| repository.refname_to_id(upstream).is_ok())),
            Err(e) if e.code() == ErrorCode::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    })
}

pub(crate) fn commit_files(vcs: Vcs, files: &[&Path], message: &str) -> Result<(), Error> {
    let Some(first) = files.first() else {
        return Ok(());
    };
    with_repository(vcs, first, |repository, _| {
        let mut paths = Vec::new();
        for file in files {
            let path = relative(repository, file)?;
            if file_state(repository, &path)? != State::Ignored {
                paths.push(path);
            }
        }
        if paths.is_empty() {
            return Ok(());
        }
        let mut index = repository.index()?;
        for path in &paths {
            index.add_path(path)?;
        }
        index.write()?;
        // The commit's tree is HEAD's with these files replaced, built apart from the repository's
        // index so that other staged changes stay staged and uncommitted.
        let parent = match repository.head() {
            Ok(head) => Some(head.peel_to_commit()?),
            Err(e) if e.code() == ErrorCode::UnbornBranch => None,
            Err(e) => return Err(e.into()),
        };
        let mut replaced = Index::new()?;
        if let Some(parent) = &parent {
            replaced.read_tree(&parent.tree()?)?;
        }
        for path in &paths {
            let entry = index
                .get_path(path, 0)
                .ok_or_else(|| refused("a file added to the index is missing from it"))?;
            replaced.add(&entry)?;
        }
        let tree = replaced.write_tree_to(repository)?;
        if parent.as_ref().is_some_and(|p| p.tree_id() == tree) {
            return Ok(());
        }
        let signature = repository.signature()?;
        let parents: Vec<_> = parent.iter().collect();
        repository.commit(
            Some("HEAD"),
            &signature,
            &signature,
            &git2::message_prettify(message, None)?,
            &repository.find_tree(tree)?,
            &parents,
        )?;
        Ok(())
    })
}

pub(crate) fn sync(vcs: Vcs, file: &Path) -> Result<(), Error> {
    with_repository(vcs, file, |repository, _| sync_repository(repository))
}

fn sync_repository(repository: &Repository) -> Result<(), LinkedError> {
    if conflicted(repository)? {
        return Err(LinkedError::Conflict);
    }
    let head = repository.head()?;
    let name = match head.name() {
        Ok(name) if head.is_branch() => name.to_owned(),
        _ => return Err(refused("HEAD is not on a branch")),
    };
    let local = head.peel_to_commit()?.id();
    let no_upstream = |e: git2::Error| match e.code() {
        ErrorCode::NotFound => refused("the branch has no upstream"),
        _ => e.into(),
    };
    let remote = repository
        .branch_upstream_remote(&name)
        .map_err(no_upstream)?;
    let upstream_name = repository
        .branch_upstream_name(&name)
        .map_err(no_upstream)?;
    fetch(repository, remote.as_str()?)?;
    let upstream = repository.refname_to_id(upstream_name.as_str()?)?;

    let (ahead, behind) = repository.graph_ahead_behind(local, upstream)?;
    let target = match (ahead, behind) {
        (_, 0) => None,
        (0, _) => Some(upstream),
        _ => Some(replay(repository, local, upstream)?),
    };
    if let Some(target) = target {
        apply(repository, &name, target)?;
    }
    let tip = target.unwrap_or(local);
    if repository.graph_ahead_behind(tip, upstream)?.0 > 0 {
        let merge = repository.branch_upstream_merge(&name)?;
        push(
            repository,
            remote.as_str()?,
            &format!("{name}:{}", merge.as_str()?),
        )?;
    }
    Ok(())
}

/// Fetches with the remote's configured refspecs. No credential or certificate callback is set:
/// libgit2's own certificate check decides.
fn fetch(repository: &Repository, remote: &str) -> Result<(), LinkedError> {
    repository
        .find_remote(remote)?
        .fetch::<&str>(&[], None, None)?;
    Ok(())
}

/// Replays the local commits onto `upstream` in memory and returns the last one. A conflict in
/// the in-memory index ends the replay; nothing in the repository was written. A commit the
/// upstream already has is skipped.
fn replay(repository: &Repository, local: Oid, upstream: Oid) -> Result<Oid, LinkedError> {
    let committer = repository.signature()?;
    let branch = repository.find_annotated_commit(local)?;
    let onto = repository.find_annotated_commit(upstream)?;
    let mut options = RebaseOptions::new();
    options.inmemory(true);
    let mut rebase =
        repository.rebase(Some(&branch), Some(&onto), Some(&onto), Some(&mut options))?;
    let mut last = upstream;
    while let Some(operation) = rebase.next() {
        match operation {
            Err(e) if e.code() == ErrorCode::MergeConflict => return Err(LinkedError::Conflict),
            other => other?,
        };
        if rebase.inmemory_index()?.has_conflicts() {
            return Err(LinkedError::Conflict);
        }
        match rebase.commit(None, &committer, None) {
            Ok(id) => last = id,
            Err(e) if e.code() == ErrorCode::Applied => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(last)
}

/// Makes the branch `name` point at `target`, with the working files and the index of its tree.
/// An uncommitted change in the way fails the sync before anything is written.
fn apply(repository: &Repository, name: &str, target: Oid) -> Result<(), LinkedError> {
    let tree = repository.find_commit(target)?.tree()?;
    let mut dry_run = CheckoutBuilder::new();
    dry_run.safe().dry_run();
    match repository.checkout_tree(tree.as_object(), Some(&mut dry_run)) {
        Err(e) if e.code() == ErrorCode::Conflict => {
            return Err(refused("an uncommitted change is in the way of the sync"));
        }
        other => other?,
    }
    let mut checkout = CheckoutBuilder::new();
    checkout.safe();
    repository.checkout_tree(tree.as_object(), Some(&mut checkout))?;
    repository
        .find_reference(name)?
        .set_target(target, "rtm: sync")?;
    Ok(())
}

/// Pushes `refspec` to `remote`; a reference the remote refuses is a failure.
fn push(repository: &Repository, remote: &str, refspec: &str) -> Result<(), LinkedError> {
    let mut rejected = None;
    {
        let mut callbacks = RemoteCallbacks::new();
        callbacks.push_update_reference(|reference, status| {
            if let Some(status) = status {
                rejected.get_or_insert_with(|| format!("{reference}: {status}"));
            }
            Ok(())
        });
        let mut options = PushOptions::new();
        options.remote_callbacks(callbacks);
        repository
            .find_remote(remote)?
            .push(&[refspec], Some(&mut options))?;
    }
    match rejected {
        Some(rejected) => Err(LinkedError::Refused(format!(
            "the remote refused {rejected}"
        ))),
        None => Ok(()),
    }
}
