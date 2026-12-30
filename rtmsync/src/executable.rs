//! Drives the `git` and `pijul` executables.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use crate::{Error, Identity, State, Vcs, resolve};

const NETWORK_TIMEOUT: Duration = Duration::from_secs(60);

/// What this backend answers for an operation only the linked backend has.
#[derive(Debug, thiserror::Error)]
#[error("not supported on this platform")]
struct NotSupported;

fn not_supported<T>() -> Result<T, Error> {
    Err(Error::Unavailable(Box::new(NotSupported)))
}

pub(crate) fn set_config_home(_: &Path) -> Result<(), Error> {
    not_supported()
}

pub(crate) fn default_identity() -> Result<Option<Identity>, Error> {
    not_supported()
}

pub(crate) fn set_default_identity(_: &Identity) -> Result<(), Error> {
    not_supported()
}

pub(crate) fn clone(_: &str, _: &Path, _: Option<&Identity>) -> Result<(), Error> {
    not_supported()
}

pub(crate) fn set_aside(_: Vcs, _: &Path, _: &str) -> Result<(), Error> {
    not_supported()
}

pub(crate) fn discard(vcs: Vcs, file: &Path) -> Result<(), Error> {
    let file = resolve(file);
    let dir = file.parent().unwrap_or(Path::new("."));
    match vcs {
        Vcs::Git => {
            let git = |args: &[&str]| output("git", command("git", dir).args(args)).map(drop);
            // Each abort fails when there is none to end. After one that fails for another reason,
            // the reset fails too.
            // shortcut: a stopped `git am` is neither and stays, so the file stays conflicted; add
            // `am --abort` if someone meets it.
            let _ = git(&["rebase", "--abort"]);
            let _ = git(&["merge", "--abort"]);
            git(&["reset", "--keep", "@{upstream}"]).map_err(Error::from)
        }
        Vcs::Pijul => {
            // Pijul keeps no record of what the remote has, so it is asked before anything changes.
            // shortcut: 1.0.0-beta.11, which Windows uses, has no `push --dry-run`, so the discard
            // fails there; compare with a clone of the remote if Windows needs it.
            let unpushed = network("pijul", dir, &["push", "--dry-run"])?;
            let unpushed: Vec<_> = unpushed.split_whitespace().collect();
            // A hand edit of the file would keep its changes from being unrecorded.
            let name = file.file_name().unwrap_or_default();
            run("pijul", dir, &["reset"], &[name])?;
            // Without a change named, `unrecord` opens an editor to choose some.
            if !unpushed.is_empty() {
                let mut unrecord = command("pijul", dir);
                unrecord.args(["unrecord", "--reset"]).args(unpushed);
                output("pijul", &mut unrecord)?;
            }
            Ok(())
        }
    }
}

pub(crate) fn has_unpushed(_: Vcs, _: &Path) -> Result<bool, Error> {
    not_supported()
}

pub(crate) fn commit_removal(_: Vcs, _: &[&Path], _: &str) -> Result<(), Error> {
    not_supported()
}

/// A failure to run an executable, with the details only a started program has.
#[derive(Debug, thiserror::Error)]
enum RunError {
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
    /// A network call ran too long and was killed.
    #[error("{program} timed out")]
    Timeout { program: &'static str },
}

impl From<RunError> for Error {
    fn from(e: RunError) -> Self {
        match e {
            RunError::Spawn { .. } => Error::Unavailable(Box::new(e)),
            RunError::Failed { .. } => Error::Failed(Box::new(e)),
            RunError::Timeout { .. } => Error::Timeout(Box::new(e)),
        }
    }
}

pub(crate) fn is_tracked(vcs: Vcs, file: &Path) -> Result<bool, Error> {
    let file = resolve(file);
    let dir = file.parent().unwrap_or(Path::new("."));
    match vcs {
        Vcs::Git => {
            let args = ["--literal-pathspecs", "ls-files", "--error-unmatch"];
            let name = file.file_name().unwrap_or_default();
            succeeded(run("git", dir, &args, &[name])).map_err(Error::from)
        }
        Vcs::Pijul => {
            let Some(path) = pijul_path(&file) else {
                return Ok(false);
            };
            let listed = output("pijul", command("pijul", dir).arg("ls"))?;
            Ok(listed.lines().any(|line| line == path))
        }
    }
}

pub(crate) fn state(vcs: Vcs, file: &Path) -> Result<State, Error> {
    let tracked = is_tracked(vcs, file)?;
    let file = resolve(file);
    let dir = file.parent().unwrap_or(Path::new("."));
    let name = file.file_name().unwrap_or_default();
    match (vcs, tracked) {
        (Vcs::Git, true) => {
            let mut status = command("git", dir);
            status
                .args(["--literal-pathspecs", "status", "--porcelain=v2", "--"])
                .arg(name);
            let changed = output("git", &mut status)?
                .lines()
                .any(|line| ["1 ", "2 ", "u "].iter().any(|p| line.starts_with(p)));
            Ok(if changed {
                State::Modified
            } else {
                State::Clean
            })
        }
        // Status shows nothing for an ignored file; check-ignore exits 1 for one not ignored.
        // It takes path names, not pathspecs, and refuses `--literal-pathspecs`.
        (Vcs::Git, false) => {
            let args = ["check-ignore", "-q"];
            match run("git", dir, &args, &[name]) {
                Ok(()) => Ok(State::Ignored),
                Err(RunError::Failed { status, .. }) if status.code() == Some(1) => {
                    Ok(State::Untracked)
                }
                Err(e) => Err(e.into()),
            }
        }
        (Vcs::Pijul, true) => {
            let mut diff = command("pijul", dir);
            diff.args(["diff", "--short", "--"]).arg(name);
            let changed = !output("pijul", &mut diff)?.trim().is_empty();
            Ok(if changed {
                State::Modified
            } else {
                State::Clean
            })
        }
        // Lists untracked files that are not ignored as `U <path>`, root-relative with the OS
        // separator, and leaves ignored ones out; `pijul add` cannot tell, it reports success
        // for an ignored file. No path argument: with one, diff adds the untracked files under
        // it, and pijul 1.0.0-beta.26 keeps them added. `A` lines are added, unrecorded files.
        (Vcs::Pijul, false) => {
            let path = pijul_path(&file).unwrap_or_default();
            let listed = output(
                "pijul",
                command("pijul", dir).args(["diff", "--short", "--untracked"]),
            )?;
            // shortcut: an untracked directory is listed whole, so an ignored file inside one
            // reads as untracked; pijul cannot show ignore rules there without adding it.
            // Upgrade if pijul gains a read-only listing of untracked directories.
            let untracked = listed
                .lines()
                .filter_map(|l| l.strip_prefix("U "))
                .any(|l| !l.is_empty() && Path::new(&path).starts_with(l));
            Ok(if untracked {
                State::Untracked
            } else {
                State::Ignored
            })
        }
    }
}

pub(crate) fn is_conflicted(vcs: Vcs, file: &Path) -> Result<bool, Error> {
    let file = resolve(file);
    let dir = file.parent().unwrap_or(Path::new("."));
    match vcs {
        Vcs::Git => {
            let status = output(
                "git",
                command("git", dir).args(["status", "--porcelain=v2"]),
            )?;
            Ok(status.lines().any(|line| line.starts_with("u ")) || git_stopped(dir)?)
        }
        Vcs::Pijul => {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            let marker = |line: &str| {
                [">>>>>>> ", "======= ", "<<<<<<< "]
                    .iter()
                    .any(|m| line.starts_with(m))
            };
            Ok(text.lines().any(marker))
        }
    }
}

pub(crate) fn has_remote(vcs: Vcs, file: &Path) -> Result<bool, Error> {
    let file = resolve(file);
    let dir = file.parent().unwrap_or(Path::new("."));
    match vcs {
        Vcs::Git => {
            let args = [
                "rev-parse",
                "--abbrev-ref",
                "--symbolic-full-name",
                "@{upstream}",
            ];
            succeeded(output("git", command("git", dir).args(args)).map(drop)).map_err(Error::from)
        }
        // Prints nothing in a repository without remotes.
        Vcs::Pijul => Ok(!output("pijul", command("pijul", dir).arg("remote"))?
            .trim()
            .is_empty()),
    }
}

pub(crate) fn commit_files(vcs: Vcs, files: &[&Path], message: &str) -> Result<(), Error> {
    let Some(first) = files.first() else {
        return Ok(());
    };
    let first = resolve(first);
    let dir = first.parent().unwrap_or(Path::new("."));
    let mut paths = Vec::new();
    for file in files {
        if state(vcs, file)? == State::Ignored {
            continue;
        }
        let file = resolve(file);
        let path = file.strip_prefix(dir).map(Path::to_path_buf);
        paths.push(path.unwrap_or(file).into_os_string());
    }
    if paths.is_empty() {
        return Ok(());
    }
    let message = format!("--message={message}");
    match vcs {
        Vcs::Git => {
            run("git", dir, &["--literal-pathspecs", "add"], &paths)?;
            let staged = ["--literal-pathspecs", "diff", "--cached", "--quiet"];
            if run("git", dir, &staged, &paths).is_ok() {
                return Ok(());
            }
            // A commit with pathspecs takes only those paths, not what else is staged.
            run(
                "git",
                dir,
                &["--literal-pathspecs", "commit", &message],
                &paths,
            )
            .map_err(Error::from)
        }
        Vcs::Pijul => {
            run("pijul", dir, &["add"], &paths)?;
            // Records nothing, successfully, when the files are unchanged.
            run("pijul", dir, &["record", "--all", &message], &paths).map_err(Error::from)
        }
    }
}

pub(crate) fn sync(vcs: Vcs, file: &Path) -> Result<(), Error> {
    let file = resolve(file);
    let dir = file.parent().unwrap_or(Path::new("."));
    match vcs {
        Vcs::Git => {
            let pulled = network("git", dir, &["pull", "--rebase", "--autostash"]);
            // Also catches an autostash that did not reapply cleanly.
            if is_conflicted(vcs, &file)? {
                return Err(Error::Conflict);
            }
            pulled?;
            network("git", dir, &["push"])
                .map(drop)
                .map_err(Error::from)
        }
        Vcs::Pijul => {
            // Pijul applies conflicting changes, exits 0 and writes markers into the file. A
            // pull cut short may have written them too, so they are checked either way.
            let pulled = network("pijul", dir, &["pull", "--all"]);
            if is_conflicted(vcs, &file)? {
                return Err(Error::Conflict);
            }
            pulled?;
            network("pijul", dir, &["push", "--all"])
                .map(drop)
                .map_err(Error::from)
        }
    }
}

/// Runs a call that reaches the remote and returns what it printed.
fn network(program: &'static str, dir: &Path, args: &[&str]) -> Result<String, RunError> {
    let mut command = command(program, dir);
    // Credentials come from a helper or ssh-agent; git never asks on the terminal.
    command.args(args).env("GIT_TERMINAL_PROMPT", "0");
    output_within(program, &mut command, NETWORK_TIMEOUT)
}

fn succeeded(result: Result<(), RunError>) -> Result<bool, RunError> {
    match result {
        Ok(()) => Ok(true),
        Err(RunError::Failed { .. }) => Ok(false),
        Err(e) => Err(e),
    }
}

/// `file` relative to the root of its Pijul repository, joined with `/`, as pijul lists paths.
fn pijul_path(file: &Path) -> Option<String> {
    let root = file
        .ancestors()
        .skip(1)
        .find(|d| d.join(".pijul").exists())?;
    let relative = file.strip_prefix(root).unwrap_or(file);
    let relative: Vec<_> = relative.iter().map(|c| c.to_string_lossy()).collect();
    Some(relative.join("/"))
}

/// Whether the git repository at `dir` has a rebase or merge stopped half-way. Its paths can all
/// be resolved (no unmerged entries) while the rebase still waits for `git rebase --continue`.
fn git_stopped(dir: &Path) -> Result<bool, RunError> {
    let paths = output(
        "git",
        command("git", dir).args([
            "rev-parse",
            "--git-path",
            "rebase-merge",
            "--git-path",
            "rebase-apply",
            "--git-path",
            "MERGE_HEAD",
        ]),
    )?;
    Ok(paths.lines().any(|path| dir.join(path).exists()))
}

fn run<F: AsRef<OsStr>>(
    program: &'static str,
    dir: &Path,
    args: &[&str],
    files: &[F],
) -> Result<(), RunError> {
    let mut command = command(program, dir);
    command.args(args).arg("--").args(files);
    output(program, &mut command).map(drop)
}

fn command(program: &str, dir: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .current_dir(dir)
        // A prompt that reads stdin fails instead of waiting; prompts on the terminal still can.
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// A run blocked by another git process's `index.lock` (the app and the CLI at once) is retried
/// for about 3 s; the lock is never removed.
fn output(program: &'static str, command: &mut Command) -> Result<String, RunError> {
    let mut wait = Duration::from_millis(100);
    let mut waited = Duration::ZERO;
    loop {
        let output = command
            .output()
            .map_err(|source| RunError::Spawn { program, source })?;
        // The lock's file name in git's message is never translated, so this is locale-free.
        let locked = !output.status.success()
            && String::from_utf8_lossy(&output.stderr).contains("index.lock");
        if locked && waited < Duration::from_secs(3) {
            std::thread::sleep(wait);
            waited += wait;
            wait *= 2;
            continue;
        }
        require_success(program, output.status, &output.stderr)?;
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
}

/// Runs `command`, killing it after `timeout`, and returns its stdout. Both outputs go to
/// temporary files rather than pipes: children such as `ssh` can outlive the program and hold a
/// pipe open, so reading one to its end could block long after the program exited or was killed.
fn output_within(
    program: &'static str,
    command: &mut Command,
    timeout: Duration,
) -> Result<String, RunError> {
    let spawn = |source| RunError::Spawn { program, source };
    let (stdout_path, stdout) = private_temp_file().map_err(spawn)?;
    let (stderr_path, stderr) = private_temp_file()
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&stdout_path);
        })
        .map_err(spawn)?;
    let result = (|| {
        let mut child = command
            .stdout(stdout)
            .stderr(stderr)
            .spawn()
            .map_err(spawn)?;
        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().map_err(spawn)? {
                break status;
            }
            if started.elapsed() > timeout {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RunError::Timeout { program });
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        require_success(
            program,
            status,
            &std::fs::read(&stderr_path).unwrap_or_default(),
        )?;
        // Not defaulted: an unread list of changes would pass for an empty one.
        let stdout = std::fs::read(&stdout_path).map_err(spawn)?;
        Ok(String::from_utf8_lossy(&stdout).into_owned())
    })();
    let _ = std::fs::remove_file(&stdout_path);
    let _ = std::fs::remove_file(&stderr_path);
    result
}

/// A new file in the temporary directory, readable only by this user. It is never an existing
/// file or symlink: the directory is shared, and its names are predictable.
fn private_temp_file() -> std::io::Result<(PathBuf, std::fs::File)> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut tries = 0;
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rtmsync-{}-{n}.out", std::process::id()));
        match options.open(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && tries < 100 => tries += 1,
            opened => return opened.map(|file| (path, file)),
        }
    }
}

fn require_success(
    program: &'static str,
    status: ExitStatus,
    stderr: &[u8],
) -> Result<(), RunError> {
    if status.success() {
        Ok(())
    } else {
        Err(RunError::Failed {
            program,
            status,
            stderr: String::from_utf8_lossy(stderr).trim().to_owned(),
        })
    }
}

#[cfg(test)]
#[path = "tests/executable_process_tests.rs"]
mod process_tests;
