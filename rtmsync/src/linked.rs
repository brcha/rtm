//! Drives Git through git2 (libgit2), linked into the program. Pijul is not supported.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Once, OnceLock};

use git2::build::{CheckoutBuilder, RepoBuilder};
use git2::{
    Branch, CertificateCheckStatus, Commit, Config, ConfigLevel, Cred, CredentialType, ErrorClass,
    ErrorCode, FetchOptions, Index, Oid, PushOptions, RebaseOptions, RemoteCallbacks, Repository,
    RepositoryState, Signature, Status, Tree,
};

use crate::access::ACCESS;
use crate::{
    Access, CredentialKind, Credentials, Error, HostKey, Identity, State, Vcs, resolve, root,
};

/// How long libgit2 waits to connect, and then for each silence of the server. It bounds a
/// silence, not the whole call, and is lower than the desktop's 60 s for the whole of a pull.
const NETWORK_TIMEOUT_MS: i32 = 20_000;

/// The directory given to `set_config_home`, once the setup has applied it.
static CONFIG_HOME: OnceLock<PathBuf> = OnceLock::new();

fn setup() {
    // Without a directory the setup reports no failure.
    let _ = setup_with(None);
}

/// The process-wide setup of libgit2, run once before the first repository is opened. Only the
/// call that runs it applies its `config_home`.
fn setup_with(config_home: Option<&Path>) -> Result<(), git2::Error> {
    static SETUP: Once = Once::new();
    let mut applied = Ok(());
    SETUP.call_once(|| {
        // SAFETY: every linked operation calls this before it touches libgit2, through
        // `with_repository` or, for a clone and the default identity, directly, so no other
        // thread of the process is inside libgit2 while the `Once` runs.
        unsafe {
            // A setter that fails leaves libgit2's own defaults, which are longer.
            let _ = git2::opts::set_server_connect_timeout_in_milliseconds(NETWORK_TIMEOUT_MS);
            let _ = git2::opts::set_server_timeout_in_milliseconds(NETWORK_TIMEOUT_MS);
            if let Some(dir) = config_home {
                // An empty search path holds no file, so the global level is all that is left.
                applied = git2::opts::set_search_path(ConfigLevel::Global, dir).and_then(|()| {
                    [
                        ConfigLevel::System,
                        ConfigLevel::XDG,
                        ConfigLevel::ProgramData,
                    ]
                    .into_iter()
                    .try_for_each(|level| git2::opts::set_search_path(level, ""))
                });
                if applied.is_ok() {
                    let _ = CONFIG_HOME.set(dir.to_path_buf());
                }
            }
        }
        // After the setters: they initialise libgit2, which adding a root needs.
        #[cfg(target_os = "android")]
        // SAFETY: libgit2 is initialised by the setters above, and the `Once` keeps every other
        // thread out of it, as for the setters.
        unsafe {
            crate::roots::add_android_roots();
        }
    });
    applied
}

/// A failure of the linked backend: libgit2's, or a refusal of its own.
#[derive(Debug, thiserror::Error)]
enum LinkedError {
    /// Printed as libgit2's message alone; git2's own `Display` adds the class and code.
    #[error("{}", .0.message())]
    Git(#[from] git2::Error),
    #[error("{0}")]
    Refused(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("the repository has conflicts to resolve by hand")]
    Conflict,
    #[error("Pijul is not supported on this platform")]
    Pijul,
    #[error("the remote needs credentials and none are available")]
    CredentialsMissing,
    #[error("the remote refused the credentials")]
    CredentialsRefused,
    #[error("the host key of {} is not trusted: {}", .0.host, .0.fingerprint)]
    UntrustedHostKey(HostKey),
    /// Printed as libgit2's message alone, like `Git`.
    #[error("{}", .0.message())]
    Certificate(#[source] git2::Error),
}

impl From<LinkedError> for Error {
    fn from(e: LinkedError) -> Self {
        match e {
            LinkedError::Conflict => Error::Conflict,
            LinkedError::Pijul => Error::Unavailable(Box::new(e)),
            LinkedError::CredentialsMissing => Error::CredentialsMissing,
            LinkedError::CredentialsRefused => Error::CredentialsRefused,
            LinkedError::UntrustedHostKey(key) => Error::UntrustedHostKey(key),
            LinkedError::Certificate(_) => Error::Certificate(Box::new(e)),
            LinkedError::Git(_) | LinkedError::Refused(_) | LinkedError::Io(_) => {
                Error::Failed(Box::new(e))
            }
        }
    }
}

pub(crate) fn set_config_home(dir: &Path) -> Result<(), Error> {
    use_config_home(dir).map_err(Error::from)
}

fn use_config_home(dir: &Path) -> Result<(), LinkedError> {
    setup_with(Some(dir))?;
    if CONFIG_HOME.get().is_some_and(|home| home == dir) {
        Ok(())
    } else {
        Err(refused(
            "the configuration directory can only be set once, before the first Git operation",
        ))
    }
}

pub(crate) fn default_identity() -> Result<Option<Identity>, Error> {
    read_default_identity().map_err(Error::from)
}

fn read_default_identity() -> Result<Option<Identity>, LinkedError> {
    setup();
    let config = Config::open_default()?;
    let value = |key| match config.get_string(key) {
        Ok(value) => Ok((!value.is_empty()).then_some(value)),
        Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e),
    };
    Ok(match (value("user.name")?, value("user.email")?) {
        (Some(name), Some(email)) => Some(Identity { name, email }),
        _ => None,
    })
}

pub(crate) fn set_default_identity(identity: &Identity) -> Result<(), Error> {
    write_default_identity(identity).map_err(Error::from)
}

fn write_default_identity(identity: &Identity) -> Result<(), LinkedError> {
    let Some(home) = CONFIG_HOME.get() else {
        return Err(refused(
            "the default name and email are written only to a configuration directory of rtm's own",
        ));
    };
    // Waits for a setup that another thread is still running.
    setup();
    check_identity(identity)?;
    // Only rtm writes here, so a lock file is one a stopped app left.
    match std::fs::remove_file(home.join(".gitconfig.lock")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    write_identity(&mut Config::open(&home.join(".gitconfig"))?, identity)
}

/// Refuses what libgit2 would refuse on every commit: a blank name or email, or angle brackets.
fn check_identity(identity: &Identity) -> Result<(), LinkedError> {
    Signature::now(&identity.name, &identity.email)?;
    Ok(())
}

pub(crate) fn clone(url: &str, dir: &Path, identity: Option<&Identity>) -> Result<(), Error> {
    clone_repository(url, dir, identity).map_err(Error::from)
}

fn clone_repository(url: &str, dir: &Path, identity: Option<&Identity>) -> Result<(), LinkedError> {
    // The one string here that can hold a secret, so no message quotes it.
    if has_password(url) {
        return Err(refused(
            "the address must not carry a password: credentials come from the provider",
        ));
    }
    if std::fs::symlink_metadata(dir).is_ok() {
        return Err(LinkedError::Refused(format!(
            "{} exists already",
            dir.display()
        )));
    }
    setup();
    match identity {
        Some(identity) => check_identity(identity)?,
        None if read_default_identity()?.is_none() => {
            return Err(refused(
                "there is no default name and email for the commits, so the clone needs its own",
            ));
        }
        None => {}
    }
    let asked = RefCell::new(Asked::default());
    let result = {
        let mut options = FetchOptions::new();
        options.remote_callbacks(callbacks(url, &asked));
        RepoBuilder::new().fetch_options(options).clone(url, dir)
    };
    // libgit2 removes a directory it created when the clone fails.
    let repository = result.map_err(|e| failure(e, asked.into_inner()))?;
    let Some(identity) = identity else {
        return Ok(());
    };
    let written = repository
        .config()
        .and_then(|config| config.open_level(ConfigLevel::Local))
        .map_err(LinkedError::from)
        .and_then(|mut config| write_identity(&mut config, identity));
    if let Err(e) = written {
        drop(repository);
        let _ = std::fs::remove_dir_all(dir);
        return Err(e);
    }
    Ok(())
}

fn write_identity(config: &mut Config, identity: &Identity) -> Result<(), LinkedError> {
    config.set_str("user.name", &identity.name)?;
    config.set_str("user.email", &identity.email)?;
    Ok(())
}

/// Whether the address has the form `scheme://user:password@host/…`.
fn has_password(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or_default();
    authority
        .rsplit_once('@')
        .is_some_and(|(userinfo, _)| userinfo.contains(':'))
}

fn refused(text: &str) -> LinkedError {
    LinkedError::Refused(text.to_owned())
}

/// Runs `operation` on the Git repository holding `file`, with the file's path inside it, after
/// removing leftover lock files and finishing an interrupted sync.
fn with_repository<T>(
    vcs: Vcs,
    file: &Path,
    operation: impl FnOnce(&Repository, &Path) -> Result<T, LinkedError>,
) -> Result<T, Error> {
    let run = || {
        if vcs == Vcs::Pijul {
            return Err(LinkedError::Pijul);
        }
        setup();
        let repository = open(file)?;
        let path = relative(&repository, file)?;
        remove_lock_files(&repository)?;
        finish_recorded_sync(&repository)?;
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
        let Some(branch) = head_branch(repository)? else {
            return Ok(false);
        };
        match repository.branch_upstream_name(&branch) {
            Ok(_) => Ok(true),
            Err(e) if e.code() == ErrorCode::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    })
}

/// The full name of the branch `HEAD` is on, whether or not the branch has a commit yet.
fn head_branch(repository: &Repository) -> Result<Option<String>, LinkedError> {
    let head = repository.find_reference("HEAD")?;
    Ok(head
        .symbolic_target()?
        .filter(|target| target.starts_with("refs/heads/"))
        .map(str::to_owned))
}

/// The commit a reference points at; `None` when the reference does not exist.
fn commit_of(repository: &Repository, name: &str) -> Result<Option<Oid>, LinkedError> {
    match repository.refname_to_id(name) {
        Ok(id) => Ok(Some(id)),
        Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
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
        let parent = head_commit(repository)?;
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
        commit_tree(repository, parent.as_ref(), tree, message)
    })
}

pub(crate) fn commit_removal(vcs: Vcs, files: &[&Path], message: &str) -> Result<(), Error> {
    let Some(first) = files.first() else {
        return Ok(());
    };
    with_repository(vcs, first, |repository, _| {
        let parent = head_commit(repository)?;
        let mut index = repository.index()?;
        // HEAD's tree without these files, built apart from the repository's index as for a commit
        // of files.
        let mut rest = Index::new()?;
        if let Some(parent) = &parent {
            rest.read_tree(&parent.tree()?)?;
        }
        for file in files {
            let path = relative(repository, file)?;
            rest.remove_path(&path)?;
            index.remove_path(&path)?;
        }
        if let Some(parent) = &parent {
            let tree = rest.write_tree_to(repository)?;
            commit_tree(repository, Some(parent), tree, message)?;
        }
        // After the commit, so that a commit that failed leaves the files tracked.
        index.write()?;
        Ok(())
    })
}

/// The commit `HEAD` is at; `None` on a branch without one.
fn head_commit(repository: &Repository) -> Result<Option<Commit<'_>>, LinkedError> {
    match repository.head() {
        Ok(head) => Ok(Some(head.peel_to_commit()?)),
        Err(e) if e.code() == ErrorCode::UnbornBranch => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Commits `tree` on `HEAD`, whose commit `parent` is, unless it is the parent's own tree.
fn commit_tree(
    repository: &Repository,
    parent: Option<&Commit>,
    tree: Oid,
    message: &str,
) -> Result<(), LinkedError> {
    if parent.is_some_and(|parent| parent.tree_id() == tree) {
        return Ok(());
    }
    let signature = repository.signature()?;
    let parents: Vec<_> = parent.into_iter().collect();
    repository.commit(
        Some("HEAD"),
        &signature,
        &signature,
        &git2::message_prettify(message, None)?,
        &repository.find_tree(tree)?,
        &parents,
    )?;
    Ok(())
}

pub(crate) fn sync(vcs: Vcs, file: &Path) -> Result<(), Error> {
    with_repository(vcs, file, |repository, _| sync_repository(repository))
}

fn sync_repository(repository: &Repository) -> Result<(), LinkedError> {
    let prepared = prepare(repository)?;
    if let Some(target) = prepared.target {
        apply(repository, &prepared.branch, prepared.local, target)?;
    }
    let Some(tip) = prepared.target.or(prepared.local) else {
        return Ok(());
    };
    let to_push = match prepared.upstream {
        Some(upstream) => repository.graph_ahead_behind(tip, upstream)?.0 > 0,
        None => true,
    };
    if to_push {
        let merge = repository.branch_upstream_merge(&prepared.branch)?;
        push(
            repository,
            &prepared.remote,
            &format!("{}:{}", prepared.branch, merge.as_str()?),
        )?;
    }
    Ok(())
}

/// The upstream commit of `branch` as the last fetch left it; `None` when the branch has no
/// upstream or the upstream reference does not exist yet.
fn upstream_commit(repository: &Repository, branch: &str) -> Result<Option<Oid>, LinkedError> {
    match repository.branch_upstream_name(branch) {
        Ok(name) => commit_of(repository, name.as_str()?),
        Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// The branch `HEAD` is on, for the operations that need one.
fn current_branch(repository: &Repository) -> Result<String, LinkedError> {
    head_branch(repository)?.ok_or_else(|| refused("HEAD is not on a branch"))
}

pub(crate) fn has_unpushed(vcs: Vcs, file: &Path) -> Result<bool, Error> {
    with_repository(vcs, file, |repository, _| {
        let branch = current_branch(repository)?;
        let Some(local) = commit_of(repository, &branch)? else {
            return Ok(false);
        };
        Ok(match upstream_commit(repository, &branch)? {
            Some(upstream) => repository.graph_ahead_behind(local, upstream)?.0 > 0,
            None => true,
        })
    })
}

pub(crate) fn discard(vcs: Vcs, file: &Path) -> Result<(), Error> {
    with_repository(vcs, file, |repository, _| {
        reset_to_upstream(repository, &current_branch(repository)?)
    })
}

pub(crate) fn set_aside(vcs: Vcs, file: &Path, side: &str) -> Result<(), Error> {
    with_repository(vcs, file, |repository, _| {
        if !Branch::name_is_valid(side)? {
            return Err(refused("the name of the side branch is not valid"));
        }
        let branch = current_branch(repository)?;
        let Some(local) = commit_of(repository, &branch)? else {
            return Err(refused("the branch has no commit to set aside"));
        };
        let Some(upstream) = upstream_commit(repository, &branch)? else {
            return Err(refused("the remote has no commits to reset to"));
        };
        if in_the_way(repository, Some(local), upstream)? {
            return Err(refused("an uncommitted change is in the way of the reset"));
        }
        let remote = repository.branch_upstream_remote(&branch)?;
        let accepted = push(
            repository,
            remote.as_str()?,
            &format!("{branch}:refs/heads/{side}"),
        )?;
        if !accepted {
            return Err(refused(
                "the remote did not report the side branch as accepted",
            ));
        }
        reset_to_upstream(repository, &branch)
    })
}

/// Moves `branch` and the working files to the upstream as the last fetch left it, through the
/// sync record, so that a stop half-way is finished by the next operation.
fn reset_to_upstream(repository: &Repository, branch: &str) -> Result<(), LinkedError> {
    let Some(upstream) = upstream_commit(repository, branch)? else {
        return Err(refused("the remote has no commits to reset to"));
    };
    let local = commit_of(repository, branch)?;
    if local == Some(upstream) {
        return Ok(());
    }
    write_record(repository, local, upstream)?;
    finish_recorded_sync(repository)
}

/// What a sync works out before it writes anything to the working files. Either side may have no
/// commit yet: a branch just cloned from an empty remote, or a remote that never got the branch.
struct Prepared {
    branch: String,
    remote: String,
    local: Option<Oid>,
    upstream: Option<Oid>,
    /// The commit the branch moves to; `None` when the branch is not behind its upstream.
    target: Option<Oid>,
}

/// Fetches, then works out the commit the branch moves to.
fn prepare(repository: &Repository) -> Result<Prepared, LinkedError> {
    if conflicted(repository)? {
        return Err(LinkedError::Conflict);
    }
    let Some(branch) = head_branch(repository)? else {
        return Err(refused("HEAD is not on a branch"));
    };
    let local = commit_of(repository, &branch)?;
    let no_upstream = |e: git2::Error| match e.code() {
        ErrorCode::NotFound => refused("the branch has no upstream"),
        _ => e.into(),
    };
    let remote = repository
        .branch_upstream_remote(&branch)
        .map_err(no_upstream)?;
    let remote = remote.as_str()?.to_owned();
    let upstream_name = repository
        .branch_upstream_name(&branch)
        .map_err(no_upstream)?;
    fetch(repository, &remote)?;
    let upstream = commit_of(repository, upstream_name.as_str()?)?;

    let target = match (local, upstream) {
        (Some(local), Some(upstream)) => match repository.graph_ahead_behind(local, upstream)? {
            (_, 0) => None,
            (0, _) => Some(upstream),
            _ => {
                // Histories with no common commit cannot be replayed; the user decides.
                match repository.merge_base(local, upstream) {
                    Err(e) if e.code() == ErrorCode::NotFound => return Err(LinkedError::Conflict),
                    other => other?,
                };
                Some(replay(repository, local, upstream)?)
            }
        },
        (None, upstream) => upstream,
        (Some(_), None) => None,
    };
    Ok(Prepared {
        branch,
        remote,
        local,
        upstream,
        target,
    })
}

/// Fetches with the remote's configured refspecs.
fn fetch(repository: &Repository, remote: &str) -> Result<(), LinkedError> {
    let mut remote = repository.find_remote(remote)?;
    let asked = RefCell::new(Asked::default());
    let result = {
        let mut options = FetchOptions::new();
        options.remote_callbacks(callbacks(remote.url().unwrap_or_default(), &asked));
        remote.fetch::<&str>(&[], Some(&mut options), None)
    };
    result.map_err(|e| failure(e, asked.into_inner()))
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

/// Makes the branch `name`, now at `local`, point at `target`, with the working files and the
/// index of its tree. An uncommitted change in the way fails the sync before anything is written,
/// the record included: a record left by a refused sync would make the next operation overwrite
/// that change.
fn apply(
    repository: &Repository,
    name: &str,
    local: Option<Oid>,
    target: Oid,
) -> Result<(), LinkedError> {
    if in_the_way(repository, local, target)? {
        return Err(refused("an uncommitted change is in the way of the sync"));
    }
    write_record(repository, local, target)?;
    if let Err(e) = checkout_target(repository, target) {
        // A refused checkout wrote nothing, so there is nothing to finish.
        if matches!(&e, LinkedError::Git(git) if git.code() == ErrorCode::Conflict) {
            remove_record(repository)?;
        }
        return Err(e);
    }
    move_branch(repository, name, target)?;
    remove_record(repository)
}

/// The paths in which two trees differ; with no `old` tree, every path of `new`.
fn changed_paths(
    repository: &Repository,
    old: Option<&Tree<'_>>,
    new: &Tree<'_>,
) -> Result<Vec<PathBuf>, LinkedError> {
    let diff = repository.diff_tree_to_tree(old, Some(new), None)?;
    let mut paths = Vec::new();
    for delta in diff.deltas() {
        for file in [delta.old_file(), delta.new_file()] {
            paths.extend(file.path().map(Path::to_path_buf));
        }
    }
    Ok(paths)
}

/// Whether a change of the user's, staged or not, or an untracked file, touches a path that the
/// move from `local` to `target` changes. git2's `CheckoutBuilder::dry_run` sets libgit2's `NONE`
/// strategy, which skips the conflict check, and it cannot set `DRY_RUN`, which does it.
fn in_the_way(
    repository: &Repository,
    local: Option<Oid>,
    target: Oid,
) -> Result<bool, LinkedError> {
    let old = local.map(|id| tree_of(repository, id)).transpose()?;
    let new = tree_of(repository, target)?;
    for path in changed_paths(repository, old.as_ref(), &new)? {
        match repository.status_file(&path) {
            Ok(status) if !status.is_empty() => return Ok(true),
            Err(e) if e.code() != ErrorCode::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(false)
}

fn tree_of<'a>(repository: &'a Repository, commit: Oid) -> Result<Tree<'a>, LinkedError> {
    Ok(repository.find_commit(commit)?.tree()?)
}

fn checkout_target(repository: &Repository, target: Oid) -> Result<(), LinkedError> {
    let tree = tree_of(repository, target)?;
    let mut checkout = CheckoutBuilder::new();
    checkout.safe();
    repository.checkout_tree(tree.as_object(), Some(&mut checkout))?;
    Ok(())
}

/// Points the branch at `target`, creating it when it does not exist yet.
fn move_branch(repository: &Repository, name: &str, target: Oid) -> Result<(), LinkedError> {
    repository.reference(name, target, true, "rtm: sync")?;
    Ok(())
}

/// The file in the Git directory that says a sync is half done: the branch's commit before it
/// (all zeros when it had none), and the one it moves to.
const RECORD: &str = "rtm-sync";

/// Writes the record under a temporary name, syncs it to disk and renames it, so that it is there
/// whole or not at all.
fn write_record(repository: &Repository, old: Option<Oid>, new: Oid) -> Result<(), LinkedError> {
    let old = old.unwrap_or(Oid::ZERO_SHA1);
    let temporary = repository.path().join("rtm-sync.tmp");
    let mut file = std::fs::File::create(&temporary)?;
    std::io::Write::write_all(&mut file, format!("{old}\n{new}\n").as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&temporary, repository.path().join(RECORD))?;
    Ok(())
}

fn remove_record(repository: &Repository) -> Result<(), LinkedError> {
    match std::fs::remove_file(repository.path().join(RECORD)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Finishes a sync that was stopped between its writes. A working file left old, empty or partly
/// written would read as a change of the user's and be committed over the other device's.
fn finish_recorded_sync(repository: &Repository) -> Result<(), LinkedError> {
    let record = match std::fs::read_to_string(repository.path().join(RECORD)) {
        Ok(record) => record,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let ids: Vec<_> = record.lines().map(Oid::from_str).collect();
    let [Ok(old), Ok(new)] = ids.as_slice() else {
        return Err(refused("the record of an interrupted sync is damaged"));
    };
    let (old, new) = ((!old.is_zero()).then_some(*old), *new);
    let head = repository.find_reference("HEAD")?;
    let Some(name) = head.symbolic_target()? else {
        return Err(refused(
            "an interrupted sync cannot be finished: HEAD is not on a branch",
        ));
    };
    let current = commit_of(repository, name)?;
    if current == old {
        // Only the paths the two commits differ in can be half written.
        let old_tree = old.map(|id| tree_of(repository, id)).transpose()?;
        let new_tree = tree_of(repository, new)?;
        let paths = changed_paths(repository, old_tree.as_ref(), &new_tree)?;
        // Without a path the checkout would cover every file.
        if !paths.is_empty() {
            let mut checkout = CheckoutBuilder::new();
            checkout.force().disable_pathspec_match(true);
            for path in &paths {
                checkout.path(path);
            }
            repository.checkout_tree(new_tree.as_object(), Some(&mut checkout))?;
        }
        move_branch(repository, name, new)?;
    } else if current != Some(new) {
        return Err(refused(
            "an interrupted sync cannot be finished: the branch is neither at its old nor at its new commit",
        ));
    }
    remove_record(repository)
}

/// Removes the lock files a stopped app left: directly in the Git directory and below `refs/`.
/// Only rtm works in such a clone, one operation at a time, so none is held by anyone else.
fn remove_lock_files(repository: &Repository) -> Result<(), LinkedError> {
    fn remove_in(dir: &Path, recurse: bool) -> std::io::Result<()> {
        let entries = match std::fs::read_dir(dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                if recurse {
                    remove_in(&path, true)?;
                }
            } else if path.extension().is_some_and(|e| e == "lock") {
                std::fs::remove_file(&path)?;
            }
        }
        Ok(())
    }
    remove_in(repository.path(), false)?;
    remove_in(&repository.path().join("refs"), true)?;
    Ok(())
}

/// Pushes `refspec` to `remote`; a reference the remote refuses is a failure. Returns whether the
/// remote reported a reference as accepted.
fn push(repository: &Repository, remote: &str, refspec: &str) -> Result<bool, LinkedError> {
    let mut rejected = None;
    let mut accepted = false;
    let asked = RefCell::new(Asked::default());
    let mut remote = repository.find_remote(remote)?;
    let result = {
        let mut callbacks = callbacks(remote.url().unwrap_or_default(), &asked);
        callbacks.push_update_reference(|reference, status| {
            match status {
                Some(status) => {
                    rejected.get_or_insert_with(|| format!("{reference}: {status}"));
                }
                None => accepted = true,
            }
            Ok(())
        });
        let mut options = PushOptions::new();
        options.remote_callbacks(callbacks);
        remote.push(&[refspec], Some(&mut options))
    };
    result.map_err(|e| failure(e, asked.into_inner()))?;
    match rejected {
        Some(rejected) => Err(LinkedError::Refused(format!(
            "the remote refused {rejected}"
        ))),
        None => Ok(accepted),
    }
}

/// What one fetch or push has asked the provider so far, and why it has to fail.
#[derive(Default)]
struct Asked {
    /// The credential requests that were not for a user name alone.
    requests: u32,
    /// The refusal a callback reached; it outranks libgit2's own failure.
    verdict: Option<LinkedError>,
}

/// What the credentials rule answers libgit2's request with.
enum Answer {
    User(String),
    Token { user: String, token: String },
    Key { user: String, key: String },
}

/// The user name when the address names none: the one forges accept over SSH.
const DEFAULT_USER: &str = "git";

/// Answers a request for credentials. A request for the user name alone is answered at once and
/// not counted. Of the others only the first is passed to the provider: libgit2 asks again after
/// every refusal, without a limit. `None` fails the operation, with the reason in `asked` unless
/// the remote accepts nothing the provider could give.
fn credentials_rule(
    access: Option<&dyn Access>,
    asked: &mut Asked,
    address: &str,
    user: Option<&str>,
    accepts: CredentialType,
) -> Option<Answer> {
    let kind = if accepts.contains(CredentialType::SSH_MEMORY) {
        CredentialKind::SshKey
    } else if accepts.contains(CredentialType::USER_PASS_PLAINTEXT) {
        CredentialKind::Token
    } else if accepts.contains(CredentialType::USERNAME) {
        return Some(Answer::User(user.unwrap_or(DEFAULT_USER).to_owned()));
    } else {
        return None;
    };
    asked.requests += 1;
    if asked.requests > 1 {
        asked.verdict = Some(LinkedError::CredentialsRefused);
        return None;
    }
    let given = access.and_then(|access| access.credentials(address, kind));
    match (kind, given) {
        (CredentialKind::SshKey, Some(Credentials::SshKey(key))) => Some(Answer::Key {
            user: user.unwrap_or(DEFAULT_USER).to_owned(),
            key,
        }),
        (CredentialKind::Token, Some(Credentials::Token { user, token })) => {
            Some(Answer::Token { user, token })
        }
        _ => {
            asked.verdict = Some(LinkedError::CredentialsMissing);
            None
        }
    }
}

/// Whether the provider trusts the host key with this SHA-256; an untrusted one is recorded.
fn host_key_rule(
    access: Option<&dyn Access>,
    asked: &mut Asked,
    host: &str,
    sha256: &[u8; 32],
) -> bool {
    let key = HostKey {
        host: host.to_owned(),
        fingerprint: format!("SHA256:{}", base64_unpadded(sha256)),
    };
    let trusted = access.is_some_and(|access| access.trusts(&key));
    if !trusted {
        asked.verdict = Some(LinkedError::UntrustedHostKey(key));
    }
    trusted
}

/// Standard base64 without padding, the form OpenSSH prints a fingerprint in.
fn base64_unpadded(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = chunk.iter().enumerate().fold(0u32, |group, (i, byte)| {
            group | (u32::from(*byte) << (16 - 8 * i))
        });
        // A chunk of n bytes makes n + 1 characters.
        for i in 0..=chunk.len() {
            text.push(char::from(
                ALPHABET[((group >> (18 - 6 * i)) & 63) as usize],
            ));
        }
    }
    text
}

/// Whether the address is spoken over HTTP, where libgit2 verifies a TLS certificate itself. Only
/// without a certificate callback does it report a bad one by its own code.
fn is_http(address: &str) -> bool {
    let lower = address.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn provider() -> Option<&'static dyn Access> {
    ACCESS.get().map(|access| &**access)
}

/// The callbacks of a fetch or a push to `address`, which ask the provider.
fn callbacks<'a>(address: &str, asked: &'a RefCell<Asked>) -> RemoteCallbacks<'a> {
    let mut callbacks = RemoteCallbacks::new();
    callbacks.credentials(move |address, user, accepts| {
        let answer = credentials_rule(provider(), &mut asked.borrow_mut(), address, user, accepts);
        match answer {
            Some(Answer::User(user)) => Cred::username(&user),
            Some(Answer::Token { user, token }) => Cred::userpass_plaintext(&user, &token),
            Some(Answer::Key { user, key }) => Cred::ssh_key_from_memory(&user, None, &key, None),
            None => Err(git2::Error::new(
                ErrorCode::Auth,
                ErrorClass::Callback,
                "no credentials to give",
            )),
        }
    });
    if !is_http(address) {
        callbacks.certificate_check(move |certificate, host| {
            check_certificate(certificate, host, &mut asked.borrow_mut())
        });
    }
    callbacks
}

/// A host key is accepted or refused, never passed through: a phone has no `known_hosts` to fall
/// back on. Any other certificate is passed through, never accepted: libgit2's own check decides.
fn check_certificate(
    certificate: &git2::cert::Cert<'_>,
    host: &str,
    asked: &mut Asked,
) -> Result<CertificateCheckStatus, git2::Error> {
    let Some(key) = certificate.as_hostkey() else {
        return Ok(CertificateCheckStatus::CertificatePassthrough);
    };
    let refused = |text| git2::Error::new(ErrorCode::Certificate, ErrorClass::Ssh, text);
    let sha256 = key
        .hash_sha256()
        .ok_or_else(|| refused("the host key has no SHA-256 hash"))?;
    if host_key_rule(provider(), asked, host, sha256) {
        Ok(CertificateCheckStatus::CertificateOk)
    } else {
        Err(refused("the host key is not trusted"))
    }
}

/// What a failed fetch or push is: the refusal a callback recorded, a certificate that does not
/// verify, a refusal of the credentials given, or libgit2's failure as it is.
fn failure(e: git2::Error, asked: Asked) -> LinkedError {
    match (asked.verdict, e.code()) {
        (Some(verdict), _) => verdict,
        (None, ErrorCode::Certificate) => LinkedError::Certificate(e),
        (None, ErrorCode::Auth) if asked.requests > 0 => LinkedError::CredentialsRefused,
        (None, ErrorCode::Auth) => LinkedError::CredentialsMissing,
        (None, _) => LinkedError::Git(e),
    }
}

#[cfg(test)]
#[path = "tests/linked_access_tests.rs"]
mod access_tests;

#[cfg(test)]
#[path = "tests/linked_interrupt_tests.rs"]
mod interrupt_tests;
