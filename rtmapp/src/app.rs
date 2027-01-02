use std::collections::{HashMap, HashSet};
#[cfg(not(target_os = "android"))]
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

use chrono::{Days, Local, NaiveDate};
use eframe::egui::{
    self, Align, Color32, Frame, Layout, Margin, RichText, Stroke, Ui,
    text::{LayoutJob, TextFormat},
};
use todotxt::{LockDir, TodoContext, TodoItem, TodoLibrary, TodoProject, Uuid, WriteLock};

use crate::about;
use crate::access::{self, Access, Event, Keystore};
use crate::archive::{self, ArchiveForm};
use crate::clipboard::Pasted;
use crate::config::{self, AppConfig, RepoEntry};
use crate::creds::{Secret, Token};
use crate::edit::{self, ConfirmMove, EditForm, MoveTarget, Outcome};
use crate::files::{self, FilesForm};
use crate::insets::Insets;
#[cfg(target_os = "android")]
use crate::leave::Leave;
use crate::list::{self, RowAction, same_tag};
use crate::repos::{Answer, Background, SetupForm, Task};
use crate::settings::{self, SettingsForm};
use crate::sync::{self, Done, Failure, Found, Handles, Place, Question, Repo, RepoKey, Worker};
use crate::theme::{self, Palette};
#[cfg(not(target_os = "android"))]
use crate::update;
use crate::update::{Notice, UpdateCheck};
use rtmsync::{CredentialKind, HostKey, Identity, State};

/// How long exit waits for a job that changes not yet in the file depend on: a sync's pull and
/// push, 60 s each at most, and a little more.
const SAVE_TIMEOUT: Duration = Duration::from_secs(125);

/// How long `on_exit` waits for a sync that no change depends on.
const EXIT_SYNC_TIMEOUT: Duration = Duration::from_secs(5);

/// How soon a write is tried again while another rtm process holds the write lock.
const LOCK_RETRY: Duration = Duration::from_millis(200);

/// How often the open files are checked for changes made by another program while the window
/// shows.
const DISK_CHECK: Duration = Duration::from_secs(2);

/// How often each open file is archived while automatic archiving is on.
const ARCHIVE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// The line of a lock the user did not open.
const LOCKED: &str = "unlock needed. Sync now asks for it.";

/// The same for a clone, which asks again itself.
const NOT_UNLOCKED: &str = "The phone was not unlocked. Clone asks again.";

/// The setup form's line on a phone without a screen lock.
const SCREEN_LOCK_NEEDED: &str =
    "Set a screen lock on this phone; the key and tokens are kept behind it.";

const KEY_REFUSED: &str =
    "the remote refused the app's key. Add the key shown under Files, Access….";

/// The same for a clone, whose repository has no "Access…" yet.
const CLONE_KEY_REFUSED: &str =
    "the remote refused the app's key. Add it to the Git host with write access.";

const NO_TOKEN: &str = "the remote asks for a token. Enter one under Files, Access….";
const TOKEN_REFUSED: &str = "the remote refused the token. Check it under Files, Access….";

/// The same for a clone, whose repository has no "Access…" yet.
const CLONE_NO_TOKEN: &str = "the remote asks for a token.";
const CLONE_TOKEN_REFUSED: &str = "the remote refused the token.";

/// The line of a token that waited for a lock the user did not open.
const TOKEN_NOT_UNLOCKED: &str = "The phone was not unlocked. The token was not saved.";

/// The app line once the sign-in store was lost with the phone's key.
const STORE_LOST: &str = "The phone's key for the app's secrets was lost, so the app's SSH key and \
                          the saved tokens are gone. Add the new SSH key to the remote and enter \
                          the tokens again.";

/// What to do with the path a file dialog returned: `App::open_file` or `App::create_file`.
type OnPath = fn(&mut App, &Path);

/// The menu's shortcuts; `COMMAND` is Cmd on macOS and Ctrl elsewhere.
const NEW_FILE: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::N);
const LOAD_FILE: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O);
/// Below this window width the sidebar opens over the list instead of beside it.
const NARROW_WIDTH: f32 = 600.0;
/// Below this height the tab strip gives way to the title, leaving the add row room above a
/// phone's keyboard.
const LOW_HEIGHT: f32 = 240.0;
const SETTINGS: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Comma);
const QUIT: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Q);

pub struct App {
    config: AppConfig,
    config_path: PathBuf,
    /// One per entry of the saved session, in its order.
    files: Vec<OpenFile>,
    /// The path of the file shown (`OpenFile::path`); none when no file is open.
    active: Option<PathBuf>,
    /// The app line, above the file's: the config, a file that could not be created or opened,
    /// the quick-add input. Shown until the next successful change or config save.
    error: Option<String>,
    /// Why the config file could not be read at startup. While set, the app line shows it and the
    /// config is never saved, so the user's file stays as it is until they fix it.
    config_error: Option<String>,
    /// The quick-add input.
    new_item: String,
    /// The add row adds sub-items of one item (`sub_item_parent` says whether it still holds).
    sub_item_mode: Option<SubItemMode>,
    /// The list asks for the new parent of one item (`moved_item` says whether it still holds).
    move_mode: Option<MoveMode>,
    editing: Option<EditForm>,
    settings: Option<SettingsForm>,
    /// A file's archive settings, opened from its tab's context menu.
    archive_settings: Option<ArchiveForm>,
    /// The Files dialog, which stands in for New File and Load File where `mobile` is on.
    file_list: Option<FilesForm>,
    /// The repository setup under way, shown by the Files dialog in place of its list. It outlives
    /// the dialog while its clone runs and after it failed.
    setup: Option<SetupForm>,
    /// The thread of `repos`, started with its first task.
    background: Option<Background>,
    /// The repository whose removal is under way.
    removing_repo: Option<String>,
    /// The repositories in which the removal of a file is under way.
    removing_files: Vec<String>,
    /// The default identity of the commits as last read; `None` until the first answer.
    identity: Option<Option<Identity>>,
    /// The app keeps the Git configuration the default identity is in.
    own_identity: bool,
    /// The window is under `LOW_HEIGHT`, as of the last frame that acted on its height.
    low: bool,
    /// Whether the list of open files that stands in for the tab strip of a narrow window is open.
    chooser: bool,
    /// The About dialog is open.
    about: bool,
    /// The file whose tab's close button was clicked, while the app asks before closing it.
    confirm_close: Option<PathBuf>,
    /// The closed file whose discard button was clicked, while the app asks before discarding.
    confirm_discard: Option<PathBuf>,
    /// The repository whose discard is under way.
    discarding: Option<PathBuf>,
    /// The file whose tab is being renamed, and the name typed so far.
    renaming: Option<(PathBuf, String)>,
    /// Settings changed `sync`: reconnect once no job is outstanding (`reconnect_when_idle`).
    reconnect: bool,
    /// One worker per repository the open files sync through.
    repos: Vec<RepoSync>,
    /// The workers of repositories whose last open file was closed, until their last commit and
    /// sync are done; exit waits for them too.
    closing: Vec<Worker>,
    /// The id the next move of an item to another file gets (`Change::MoveIn`, `Change::MoveOut`).
    next_move: u64,
    /// Moves whose arriving half has been written to the target: their leaving half may now be
    /// written to the source. Kept here, not on the target, so closing the target cannot lose it.
    delivered: Vec<u64>,
    /// The open file dialog: its result, and what to do with a chosen path.
    dialog: Option<(mpsc::Receiver<Option<PathBuf>>, OnPath)>,
    updates: UpdateCheck,
    /// When the open files are next checked for outside changes, and whether the window had the
    /// focus at the last frame (gaining it checks at once).
    next_disk_check: Instant,
    focused: bool,
    /// Set on exit once the wait for another process's write lock is over, and kept until the exit
    /// is done: the changes are written, and committed, without it rather than lost.
    write_unlocked: bool,
    /// The exit sequence, from the moment the app starts to leave (`exit_step`).
    exit: Option<Exit>,
    /// In a narrow window: the sidebar is open over the list. Never saved.
    sidebar_open: bool,
    /// The app's context, lock directory and `Leave`, handed to its Git threads as well.
    handles: Handles,
    /// The platform has no file dialogs, no keyboard shortcuts and no Quit.
    mobile: bool,
    /// How much of the window lies under system bars or the keyboard; zero until reported.
    insets: Arc<Insets>,
    /// A paste the platform delivers itself, waiting for the next frame.
    pasted: Arc<Pasted>,
    /// The repositories whose sync a leave under way has still to queue.
    leaving: Option<Vec<RepoKey>>,
    /// The lock over the sign-in store, where the platform has one to keep it behind.
    access: Option<Access>,
    /// The host key the last sync of a repository met and the app does not trust, by the
    /// repository's name.
    host_keys: HashMap<String, HostKey>,
    /// The setup actions that wait for the lock to open.
    locked_tasks: Vec<Task>,
    /// The token that waits for it, with its repository's name.
    locked_token: Option<(String, Token)>,
}

/// What asks for a sync, which decides what a closed lock does to it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Trigger {
    /// "Sync now", which may show the phone's prompt again.
    User,
    /// The check on open, the timer and the like.
    Automatic,
    /// A closing tab, the exit and leaving the phone app, which never ask and do not wait.
    Leaving,
}

/// The sub-item mode of the add row: whose sub-items it adds.
struct SubItemMode {
    /// The file the parent is in.
    path: PathBuf,
    /// The parent's index in it, as last found.
    parent: usize,
    /// The parent as it is now, to find it again when the list is renumbered.
    item: TodoItem,
    /// The add row's input still has to take the focus.
    focus: bool,
}

/// The pick mode of the list: whose new parent it asks for.
struct MoveMode {
    /// The file the item is in.
    path: PathBuf,
    /// The item's index in it, as last found.
    index: usize,
    /// The item as it is now, to find it again when the list is renumbered.
    item: TodoItem,
    /// The mode was started by a drag of the item's row and ends with it.
    drag: bool,
}

/// Where the exit is and when it gives up waiting; see `App::exit_step`.
#[derive(Clone, Copy)]
struct Exit {
    step: ExitStep,
    /// When a sync that no change depends on is given up; `None` waits for it as for a save.
    sync_until: Option<Instant>,
    /// When everything else is given up: `SAVE_TIMEOUT` from the start of the step.
    save_until: Instant,
    /// A close request was held back, so the window shows the wait (`App::exit_frame`).
    held: bool,
}

impl Exit {
    fn new(now: Instant) -> Self {
        Self {
            step: ExitStep::Jobs,
            sync_until: None,
            save_until: now + SAVE_TIMEOUT,
            held: false,
        }
    }

    /// When the jobs of `worker` are given up: a sync alone gets `sync_until`, a job that changes
    /// are waiting behind (`waiting`) or a commit gets `save_until`.
    fn limit(&self, worker: &Worker, waiting: bool) -> Instant {
        if waiting || worker.committing() || !worker.syncing() {
            self.save_until
        } else {
            self.sync_until.unwrap_or(self.save_until)
        }
    }
}

/// The steps of the exit, in order.
#[derive(Clone, Copy)]
enum ExitStep {
    /// The outstanding jobs of the open files' repositories.
    Jobs,
    /// Pending changes held back by another process's write lock, and the held changes still to
    /// be committed one by one.
    Lock,
    /// The sync queued once everything is written.
    LastSync,
    /// The jobs of repositories whose last file was closed.
    Closed,
    Done,
}

/// One repository's sync: the worker that runs all its git or pijul calls, for every open file
/// in it.
struct RepoSync {
    key: RepoKey,
    worker: Worker,
    /// The sync line in the header: a failed pull or push.
    status: Option<String>,
    /// When the last sync was asked for; the next one is due `sync_interval_minutes` later.
    last_sync: Instant,
    /// A sync waits for the lock to open.
    waiting: bool,
}

/// What belongs to one open todo.txt.
#[derive(Default)]
struct OpenFile {
    /// Its entry's path: canonical once loaded, as the config gave it until then. It names the
    /// file while it is not loaded (missing, failed, closed by a conflict or "Don't open").
    path: PathBuf,
    /// The tab's label: its entry's `name`, else the file name.
    name: String,
    library: Option<TodoLibrary>,
    /// The repository it syncs through, a key of `App::repos`.
    repo: Option<RepoKey>,
    /// The repository whose conflict closed the file, until it is loaded again.
    conflict: Option<RepoKey>,
    /// Why it does not sync, for the header: a check that failed (for example `git` missing).
    not_syncing: Option<String>,
    /// Its check on open is running on the repository's worker; its changes wait for it.
    checking: bool,
    /// The file line, below the app's: what happened to this file (a failed load at startup, a
    /// conflict, outside changes, a failed write, commit or reload, changes a pull dropped). Shown
    /// until the next successful change or until a file is opened in its place.
    error: Option<String>,
    /// Changes applied to `library` but not yet written: the file is written only while the worker
    /// is idle, and these are redone on the file a pull brings.
    pending: Vec<Change>,
    /// The VCSs to choose from when the file's directory belongs to several.
    choose_vcs: Option<Vec<rtmsync::Vcs>>,
    /// The question about the file's outside changes or untracked state, asked before it syncs.
    asking: Option<(Repo, Question)>,
    /// The edit dialog's item as it was when the dialog opened, and what deleting it would remove,
    /// so a pull that changed either is noticed.
    edited: Option<TodoItem>,
    deleting: Option<Vec<TodoItem>>,
    /// A completion that takes sub-items too, applied only when `complete_question` is answered.
    completion: Option<Change>,
    /// A pull changed the edit dialog's item, or what deleting it would remove; Save and Delete
    /// are refused.
    stale: bool,
    /// The tags selected in the sidebar: the list shows only the items that carry all of
    /// them. Kept for the run, not saved.
    projects: Vec<TodoProject>,
    contexts: Vec<TodoContext>,
    /// The `uuid:`s of the items whose sub-items the list hides. Kept for the run, not saved; a
    /// uuid, unlike a file index, survives a reload that renumbers the list.
    collapsed: HashSet<Uuid>,
    /// The file's modification time and size after the app's last load or write: anything else
    /// means another program changed it.
    seen: Option<(SystemTime, u64)>,
    /// The last write found the write lock held by another rtm process: the changes wait, and the
    /// lock is tried again at this time.
    locked_out: Option<Instant>,
    /// When it was last archived, automatically or from the menu; the next automatic archive is
    /// due `ARCHIVE_INTERVAL` later.
    archived_at: Option<Instant>,
    /// The cutoff of an archive waiting for the archive's state, or for the answer about its
    /// outside changes.
    archive_wait: Option<NaiveDate>,
    /// The archive has changes rtm did not commit: the question about them is open (shown when
    /// the file's tab is).
    archive_asking: bool,
    /// The repository ignores the archive, as its last check found; unknown before the first
    /// check and while the archive is missing.
    archive_ignored: Option<bool>,
}

impl App {
    #[cfg(not(target_os = "android"))]
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        App::with_config(
            cc,
            config::config_path(),
            update::url(),
            LockDir::Shared,
            None,
        )
    }

    /// `new` with the config at `config_path` and the release list at `update_url`: the UI tests
    /// start the app on a temp config, so they never read or write the user's, and on a local
    /// server or a closed port, so they never reach the network. `keystore` is the phone's side of
    /// the lock, where the platform has one.
    pub fn with_config(
        cc: &eframe::CreationContext<'_>,
        config_path: PathBuf,
        update_url: String,
        locks: LockDir,
        keystore: Option<Box<dyn Keystore>>,
    ) -> Self {
        theme::install(&cc.egui_ctx);
        let (mut config, config_error) = match AppConfig::load(&config_path) {
            Ok(config) => (config, None),
            Err(e) => (
                AppConfig::default(),
                Some(format!(
                    "Could not read the config, so changes to the settings and tabs are not saved \
                     until it is fixed and the app restarted: {e}"
                )),
            ),
        };
        cc.egui_ctx.set_theme(theme::preference(&config.theme));
        let (files, active) = open_session(&mut config);
        let updates = UpdateCheck::new(update_url, config.check_for_updates, Instant::now());
        let access = keystore.map(|phone| Access::new(config_path.with_file_name("creds"), phone));
        if let Some(access) = &access {
            access.prepare();
        }
        let mut app = App {
            config,
            config_path,
            files,
            active,
            error: None,
            config_error,
            new_item: String::new(),
            sub_item_mode: None,
            move_mode: None,
            editing: None,
            settings: None,
            archive_settings: None,
            file_list: None,
            setup: None,
            background: None,
            removing_repo: None,
            removing_files: Vec::new(),
            identity: None,
            own_identity: false,
            low: false,
            chooser: false,
            about: false,
            confirm_close: None,
            confirm_discard: None,
            discarding: None,
            renaming: None,
            reconnect: false,
            repos: Vec::new(),
            closing: Vec::new(),
            next_move: 0,
            delivered: Vec::new(),
            dialog: None,
            updates,
            next_disk_check: Instant::now(),
            focused: false,
            write_unlocked: false,
            exit: None,
            sidebar_open: false,
            handles: Handles {
                ctx: cc.egui_ctx.clone(),
                locks,
                leave: Arc::default(),
            },
            mobile: cfg!(any(target_os = "android", feature = "force-mobile")),
            insets: Arc::default(),
            pasted: Arc::default(),
            leaving: None,
            access,
            host_keys: HashMap::new(),
            locked_tasks: Vec::new(),
            locked_token: None,
        };
        app.connect_all();
        app
    }

    /// The app on what the platform writes to: `insets`, kept up to date, and `pasted`. Its lock
    /// answers `rtmsync` from here on.
    #[cfg(target_os = "android")]
    pub fn with_platform(mut self, insets: Arc<Insets>, pasted: Arc<Pasted>) -> Self {
        self.insets = insets;
        self.pasted = pasted;
        self.own_identity = true;
        if let Some(access) = &self.access {
            // Only once per process, which ends with its activity.
            let _ = rtmsync::set_access(Box::new(access.clone()));
        }
        self
    }

    /// What the activity's thread asks and waits on.
    #[cfg(target_os = "android")]
    pub fn leave(&self) -> Arc<Leave> {
        self.handles.leave.clone()
    }

    fn file(&self) -> Option<&OpenFile> {
        let active = self.active.as_deref()?;
        self.files.iter().find(|file| file.is(active))
    }

    fn file_mut(&mut self) -> Option<&mut OpenFile> {
        find_file(&mut self.files, self.active.as_deref())
    }

    fn library(&self) -> Option<&TodoLibrary> {
        self.file()?.library.as_ref()
    }

    fn repo_of(&self, file: &OpenFile) -> Option<&RepoSync> {
        let key = file.repo.as_ref()?;
        self.repos.iter().find(|repo| &repo.key == key)
    }

    /// Starts sync for the shown file: its check on open runs on the repository's worker, and the
    /// file syncs once that passes (`checked`). A file it replaced has left its repository first.
    fn connect(&mut self) {
        let Some(file) = find_file(&mut self.files, self.active.as_deref()) else {
            return;
        };
        file.connect(&mut self.repos, &self.config, &self.handles);
        self.prune();
    }

    fn connect_all(&mut self) {
        for file in &mut self.files {
            file.connect(&mut self.repos, &self.config, &self.handles);
        }
        self.prune();
    }

    /// The result of the check on open of the open file at `path`.
    fn checked(&mut self, path: &Path, found: Found) {
        let Some(file) = self
            .files
            .iter_mut()
            .find(|file| file.checking && file.is(path))
        else {
            return;
        };
        file.checking = false;
        match found {
            Found::Repo(repo) => {
                // A sync queued before the file joined did not list it; read what it pulled.
                file.reload(self.editing.as_mut());
                if let Some(joined) = find_repo(&mut self.repos, file.repo.as_ref()) {
                    joined.worker.found_remote(repo.remote());
                }
                self.sync_repo(&repo.key(), Instant::now());
            }
            Found::Ask(repo, question) => {
                file.reload(self.editing.as_mut());
                file.asking = Some((repo, question));
            }
            Found::NoSync => file.repo = None,
            Found::Conflicted => file.close_conflicted(self.mobile),
            Found::Unavailable(e) => {
                file.repo = None;
                file.not_syncing = Some(format!("Not syncing: {e}"));
            }
        }
        self.prune();
        if self.library().is_none() {
            // A conflicted repository closed the shown file.
            self.close_editor();
        }
    }

    /// Stops the repositories no open file syncs through any more (their workers end once their
    /// queues are done).
    fn prune(&mut self) {
        let files = &self.files;
        self.repos.retain(|repo| {
            files
                .iter()
                .any(|file| file.repo.as_ref() == Some(&repo.key))
        });
    }

    fn sync_repo(&mut self, key: &RepoKey, now: Instant) {
        self.queue_sync(key, Trigger::Automatic, now);
    }

    /// Queues every sync. A repository whose address needs the closed lock waits for it, except
    /// where the app is leaving it.
    fn queue_sync(&mut self, key: &RepoKey, trigger: Trigger, now: Instant) {
        let closed =
            (self.access.as_ref()).filter(|access| !access.is_open() && self.needs_lock(&key.root));
        let Some(repo) = find_repo(&mut self.repos, Some(key)) else {
            return;
        };
        let Some(access) = closed.filter(|_| repo.worker.has_remote()) else {
            repo.sync(&self.files, now);
            return;
        };
        repo.last_sync = now;
        if trigger == Trigger::Leaving {
            return;
        }
        match access.open(trigger == Trigger::User) {
            Ok(()) => repo.waiting = true,
            Err(e) => repo.status = Some(format!("Not synced: {e}")),
        }
    }

    /// Whether syncing the repository at `root` needs the lock: it is one of `repos/` that signs
    /// in with something behind it.
    fn needs_lock(&self, root: &Path) -> bool {
        self.repo_at(root).is_some_and(|repo| self.uses_lock(repo))
    }

    /// Whether `repo` signs in with the SSH key or with a saved token.
    fn uses_lock(&self, repo: &RepoEntry) -> bool {
        match access::kind_of(&repo.url) {
            Some(CredentialKind::SshKey) => true,
            Some(CredentialKind::Token) => {
                (self.access.as_ref()).is_some_and(|access| access.has_token(&repo.name))
            }
            None => false,
        }
    }

    /// The entry of the repository of `repos/` at `root`.
    fn repo_at(&self, root: &Path) -> Option<&RepoEntry> {
        let repos = self.repos_dir();
        (self.config.repos.iter())
            .find(|repo| resolve(&repos.join(&repo.name)).is_ok_and(|dir| dir == root))
    }

    /// Keeps the host key a sync of the repository `name` met, for "Access…".
    fn keep_host_key(&mut self, name: &str, failure: &Failure) {
        if self.access.is_some()
            && let Failure::HostKey(key) = failure
        {
            self.host_keys.insert(name.to_owned(), key.clone());
        }
    }

    /// The line for a failed sync of the repository listed under the address `url`: what to do
    /// about it where the app signs in itself, the error's text otherwise.
    fn failure_line(&self, url: Option<&str>, failure: &Failure) -> String {
        let Some(access) = &self.access else {
            return failure.to_string();
        };
        let kind = url.and_then(access::kind_of);
        let ssh = kind == Some(CredentialKind::SshKey);
        let https = kind == Some(CredentialKind::Token);
        match failure {
            Failure::NoCredentials if https => NO_TOKEN.to_owned(),
            Failure::Refused if https => TOKEN_REFUSED.to_owned(),
            Failure::NoCredentials if ssh && access.secure() => LOCKED.to_owned(),
            Failure::NoCredentials if ssh => access::NO_SCREEN_LOCK.to_owned(),
            Failure::Refused if ssh => KEY_REFUSED.to_owned(),
            Failure::HostKey(key) if ssh && access.changed(key) => {
                format!(
                    "the host key of {} has changed. See Files, Access….",
                    key.host
                )
            }
            Failure::HostKey(key) if ssh => format!(
                "the host key of {} is not trusted yet. Check it under Files, Access….",
                key.host
            ),
            Failure::Certificate(text) => {
                format!("the server's certificate could not be verified: {text}")
            }
            _ => failure.to_string(),
        }
    }

    /// Says in the setup form, and on the app line while the dialog is closed, why the clone of
    /// `name` failed.
    fn clone_failed(&mut self, name: &str, line: String) {
        if self.file_list.is_none() {
            self.error = Some(format!("Could not set up {name}: {line}"));
        }
        if let Some(form) = &mut self.setup {
            form.cloning = false;
            form.error = Some(line);
        }
    }

    /// Queues a setup action that syncs over SSH once the lock is open, asking for it.
    fn queue_unlocked(&mut self, task: Task) {
        let closed = self.access.as_ref().filter(|access| !access.is_open());
        let Some(access) = closed else {
            self.queue(task);
            return;
        };
        match access.open(true) {
            Ok(()) => self.locked_tasks.push(task),
            Err(why) => self.lock_refused(task, Some(why)),
        }
    }

    /// What becomes of a setup action whose lock stays closed, for the reason `why`, or because
    /// the user did not open it.
    fn lock_refused(&mut self, task: Task, why: Option<String>) {
        match task {
            Task::Clone { name, .. } => {
                if let Some(access) = &self.access {
                    access.set_clone_token(None);
                }
                self.clone_failed(&name, why.unwrap_or_else(|| NOT_UNLOCKED.to_owned()));
            }
            // The file goes anyway; only the sync is left out.
            Task::RemoveFile {
                name, dir, file, ..
            } => self.queue(Task::RemoveFile {
                name,
                dir,
                file,
                not_synced: Some(why.unwrap_or_else(|| LOCKED.to_owned())),
            }),
            _ => {}
        }
    }

    /// The app's SSH key as the dialog shows it.
    fn shown_key(&self) -> Option<files::PublicKey> {
        let access = self.access.as_ref()?;
        (access.public_key().map(files::PublicKey::Ready))
            .or_else(|| access.is_making().then_some(files::PublicKey::Making))
    }

    /// The host key the dialog asks about, and whether another one is accepted for its host.
    fn asked_host(&self) -> Option<(HostKey, bool)> {
        let access = self.access.as_ref()?;
        let key = match &self.setup {
            Some(form) => form.host_key.as_ref(),
            None => self
                .host_keys
                .get(self.file_list.as_ref()?.access.as_ref()?),
        }?;
        Some((key.clone(), access.changed(key)))
    }

    /// Makes the store if there is none, for a form that shows the key, and returns the form's line
    /// where none can be made.
    fn prepare_sign_in(&self) -> Option<String> {
        let access = self.access.as_ref()?;
        access.prepare();
        (!access.secure()).then(|| SCREEN_LOCK_NEEDED.to_owned())
    }

    /// Accepts the host key the dialog asks about, then does what met it again: the clone, or the
    /// sync of a repository with an open file.
    fn trust_host(&mut self) {
        let Some(access) = self.access.clone() else {
            return;
        };
        let failed = |e: std::io::Error| format!("Could not save the host key: {e}");
        if let Some(form) = &mut self.setup {
            let Some(key) = form.host_key.clone() else {
                return;
            };
            match access.trust(key) {
                Ok(()) => self.start_clone(),
                Err(e) => form.error = Some(failed(e)),
            }
            return;
        }
        let Some(list) = &mut self.file_list else {
            return;
        };
        let Some(name) = list.access.clone() else {
            return;
        };
        let Some(key) = self.host_keys.get(&name).cloned() else {
            return;
        };
        if let Err(e) = access.trust(key) {
            list.error = Some(failed(e));
            return;
        }
        self.host_keys.remove(&name);
        self.sync_listed(&name);
    }

    /// Syncs the repository `name` for the user, if a file of it is open.
    fn sync_listed(&mut self, name: &str) {
        let dir = resolve(&self.listed_dir(Some(name))).ok();
        let open = (self.repos.iter()).find(|repo| Some(&repo.key.root) == dir.as_ref());
        if let Some(key) = open.map(|repo| repo.key.clone()) {
            self.queue_sync(&key, Trigger::User, Instant::now());
        }
    }

    /// Saves what "Access…" holds as the token of its repository, then syncs that one.
    fn save_token(&mut self) {
        let Some(access) = &self.access else {
            return;
        };
        let Some(list) = &mut self.file_list else {
            return;
        };
        let Some(name) = list.access.clone() else {
            return;
        };
        let Some(repo) = self.config.repos.iter().find(|repo| repo.name == name) else {
            return;
        };
        let secret = Secret(list.token.0.trim().to_owned());
        list.error = if !access.secure() {
            Some(SCREEN_LOCK_NEEDED.to_owned())
        } else if secret.0.is_empty() {
            Some("Enter a token.".to_owned())
        } else {
            None
        };
        if list.error.is_none() {
            let token = Token {
                url: repo.url.clone(),
                user: list.user.trim().to_owned(),
                secret,
            };
            self.save_when_open(name, token);
        }
    }

    /// Saves `token` once the lock is open, asking for it.
    fn save_when_open(&mut self, name: String, token: Token) {
        let Some(access) = self.access.clone() else {
            return;
        };
        let saved = match access.open(true) {
            Ok(()) if !access.is_open() => {
                self.locked_token = Some((name, token));
                return;
            }
            opened => opened.and_then(|()| access.save_token(&name, token)),
        };
        let list = self.file_list.as_mut();
        match (saved, list) {
            (Ok(()), list) => {
                if let Some(list) = list {
                    list.user.clear();
                    list.token = Secret::default();
                    list.error = None;
                }
                self.sync_listed(&name);
            }
            (Err(e), Some(list)) => list.error = Some(e),
            (Err(e), None) => self.error = Some(e),
        }
    }

    fn remove_token(&mut self) {
        let Some(access) = &self.access else {
            return;
        };
        let Some(list) = &mut self.file_list else {
            return;
        };
        let Some(name) = &list.access else {
            return;
        };
        let removed = access.remove_token(name);
        list.error = removed
            .err()
            .map(|e| format!("The token could not be removed: {e}"));
    }

    /// Acts on what the phone's answer changed: the syncs that waited for the lock run, or their
    /// lines say why not.
    fn access_results(&mut self) {
        let Some(event) = self.access.as_ref().and_then(Access::poll) else {
            return;
        };
        let waiting: Vec<RepoKey> = (self.repos.iter_mut())
            .filter_map(|repo| std::mem::take(&mut repo.waiting).then(|| repo.key.clone()))
            .collect();
        let tasks = std::mem::take(&mut self.locked_tasks);
        let token = self.locked_token.take();
        // `Err` where the lock stays closed, with why unless the user did not open it.
        let opened = match event {
            Event::Opened => Ok(()),
            Event::StartedOver => {
                self.error = Some(STORE_LOST.to_owned());
                Ok(())
            }
            Event::Refused => Err(None),
            Event::Failed(reason) => {
                log::warn!("{reason}");
                // A form that waits for the key says why there is none.
                if let Some(form) = &mut self.setup {
                    form.error = Some(reason.clone());
                } else if let Some(list) = &mut self.file_list
                    && list.access.is_some()
                {
                    list.error = Some(reason.clone());
                }
                Err(Some(reason))
            }
        };
        // Queued again once the lock is open, or while a new store is being made.
        for task in tasks {
            match &opened {
                Ok(()) => self.queue_unlocked(task),
                Err(why) => self.lock_refused(task, why.clone()),
            }
        }
        if let Some((name, token)) = token {
            match &opened {
                // Waits again while a new store is being made.
                Ok(()) => self.save_when_open(name, token),
                Err(why) => {
                    let line = why.clone();
                    if let Some(list) = &mut self.file_list {
                        list.error = Some(line.unwrap_or_else(|| TOKEN_NOT_UNLOCKED.to_owned()));
                    }
                }
            }
        }
        for key in waiting {
            let Err(why) = &opened else {
                self.sync_repo(&key, Instant::now());
                continue;
            };
            if let Some(repo) = find_repo(&mut self.repos, Some(&key)) {
                let why = why.as_deref().unwrap_or(LOCKED);
                repo.status = Some(format!("Not synced: {why}"));
            }
        }
    }

    /// The answer to `asking`: yes commits the outside changes or adds the file, then syncs; no
    /// closes a modified file, and opens an untracked one without sync (asked again next time).
    fn handle_sync_answer(&mut self, yes: bool) {
        let Some(file) = find_file(&mut self.files, self.active.as_deref()) else {
            return;
        };
        let Some((repo, question)) = file.asking.take() else {
            return;
        };
        if yes {
            let change = repo.outside_change(question);
            let path = file.loaded_path();
            if let Some(joined) = find_repo(&mut self.repos, file.repo.as_ref()) {
                joined.worker.found_remote(repo.remote());
                if let Some(path) = path {
                    // The worker takes the lock itself.
                    joined.worker.commit(vec![path], change, None, false);
                }
            }
            self.sync_repo(&repo.key(), Instant::now());
        } else if question == Question::Modified {
            file.close_modified();
            self.close_editor();
            // A move into this file can no longer arrive (see `restore_lost_moves`).
            self.flush();
        } else {
            // Opened without sync, asked again next time.
            file.repo = None;
        }
        self.prune();
    }

    /// Archives the item trees of the open file at `path` whose items were all completed more
    /// than the configured number of days ago. A synced file's archive is checked for outside
    /// changes on the repository's worker first (`archive_state`); nothing happens when no item
    /// would move.
    fn archive(&mut self, path: &Path, now: Instant) {
        let (_, days) = self.config.archive_rule(path);
        let cutoff = Local::now()
            .date_naive()
            .checked_sub_days(Days::new(days))
            .unwrap_or(NaiveDate::MIN);
        let Some(file) = find_file(&mut self.files, Some(path)) else {
            return;
        };
        file.archived_at = Some(now);
        if file.broken_links().is_some() {
            return;
        }
        let Some(library) = &file.library else {
            return;
        };
        if library.archivable(Some(cutoff)).moved.is_empty() {
            return;
        }
        match find_repo(&mut self.repos, file.repo.as_ref()) {
            Some(repo) => {
                let todo = PathBuf::from(&library.file_name);
                repo.worker.archive_state(todo, library.archive_path());
                file.archive_wait = Some(cutoff);
            }
            None => file.queue_archive(cutoff),
        }
        self.flush();
    }

    /// The state of the archive of the open file at `path`: changes rtm did not commit are asked
    /// about first (`archive_question`); otherwise the waiting archive is queued.
    fn archive_state(&mut self, path: &Path, state: Option<State>) {
        let Some(file) = self.files.iter_mut().find(|file| file.is(path)) else {
            return;
        };
        file.archive_ignored = state.map(|state| state == State::Ignored);
        let Some(cutoff) = file.archive_wait else {
            return;
        };
        if state == Some(State::Modified) {
            file.archive_asking = true;
        } else {
            file.archive_wait = None;
            file.queue_archive(cutoff);
        }
    }

    /// The answer to `archive_question`: yes commits the archive's outside changes, then
    /// archives; no leaves both files as they are until the next archive.
    fn answer_archive(&mut self, yes: bool) {
        let Some(file) = find_file(&mut self.files, self.active.as_deref()) else {
            return;
        };
        file.archive_asking = false;
        let Some(cutoff) = file.archive_wait.take() else {
            return;
        };
        let Some(library) = &file.library else {
            return;
        };
        if !yes {
            return;
        }
        if let Some(repo) = find_repo(&mut self.repos, file.repo.as_ref()) {
            // The worker takes the lock itself; the archive is written after this commit, as
            // `flush` waits for an idle worker.
            repo.worker.commit(
                vec![library.archive_path()],
                rtmsync::Change::OutsideChanges,
                None,
                false,
            );
        }
        file.queue_archive(cutoff);
        self.flush();
    }

    /// Archives each loaded file once a day while automatic archiving is on, the first time once
    /// its check on open is done, and asks for a repaint when the next one is due.
    fn archive_due(&mut self, now: Instant) {
        // Whether `file` could archive now, the interval aside. It also filters the next repaint:
        // a file that cannot archive must not set a wait of 0 on every frame.
        let ready = |config: &AppConfig, file: &OpenFile| {
            config.archive_rule(&file.path).0
                && file.library.is_some()
                && !file.checking
                && file.choose_vcs.is_none()
                && file.asking.is_none()
                && !file.archive_asking
                && file.archive_wait.is_none()
        };
        let paths: Vec<_> = self
            .files
            .iter()
            .filter(|file| ready(&self.config, file))
            .filter(|file| {
                file.archived_at
                    .is_none_or(|at| now.duration_since(at) >= ARCHIVE_INTERVAL)
            })
            .map(|f| f.path.clone())
            .collect();
        for path in paths {
            self.archive(&path, now);
        }
        let next = self
            .files
            .iter()
            .filter(|file| ready(&self.config, file))
            .filter_map(|file| file.archived_at)
            .map(|at| (at + ARCHIVE_INTERVAL).saturating_duration_since(now))
            .min();
        if let Some(wait) = next {
            self.handles.ctx.request_repaint_after(wait);
        }
    }

    /// Whether any repository has a job outstanding: Settings' reconnect waits for it.
    fn busy(&self) -> bool {
        self.repos.iter().any(|repo| repo.worker.busy())
    }

    /// Applies `change` to the list at once and writes it when the worker is idle. A file with
    /// broken links takes only the fix of the problem `OpenFile::broken_links` names.
    fn apply(&mut self, change: Change) {
        let Some(file) = self.file_mut() else {
            return;
        };
        let allowed = match file.broken_links() {
            None => true,
            Some(BrokenLinks::RepeatedUuids(_)) => matches!(change, Change::RemoveRepeatedUuids),
            Some(BrokenLinks::Cycles(_)) => matches!(change, Change::RemoveLinkCycles),
            Some(BrokenLinks::MissingParents(_)) => {
                matches!(change, Change::RemoveMissingParents)
            }
        };
        if !allowed {
            return;
        }
        let Some(library) = &mut file.library else {
            return;
        };
        if change.redo(library) {
            file.error = None;
            file.pending.push(change);
            self.error = None;
            self.flush();
        }
    }

    /// Writes every open file's pending changes whose repository is idle (see `OpenFile::flush`),
    /// then puts back the items of moves whose arriving half was lost.
    fn flush(&mut self) {
        loop {
            let delivered = self.delivered.len();
            for file in &mut self.files {
                // A failed write is in the file's line.
                let repo = find_repo(&mut self.repos, file.repo.as_ref());
                let unlocked = self.write_unlocked;
                let _ = file.flush(
                    repo,
                    &mut self.delivered,
                    self.editing.as_mut(),
                    unlocked,
                    &self.handles.locks,
                );
            }
            // Again when a pass wrote a move's arriving half (its source may come before its
            // target), or a failed move's item was put back (its edit is pending).
            if self.delivered.len() == delivered && !self.restore_lost_moves() {
                break;
            }
        }
        if let Some(retry) = self.files.iter().filter_map(|file| file.locked_out).min() {
            self.handles
                .ctx
                .request_repaint_after(retry.saturating_duration_since(Instant::now()));
        }
    }

    /// Puts an item back in its file when the arriving half of its move is lost: not written to the
    /// target, and no longer pending in a loaded file (the target was closed by a conflict or "Don't
    /// open"; a target whose write failed keeps its half pending). The leaving half is replaced
    /// with the edit dialog's changes, if any, and the source read again, so the item is where it
    /// was, edited. The source's file line names it. True when an item was put back.
    fn restore_lost_moves(&mut self) -> bool {
        let arriving = |id: u64| {
            self.files.iter().any(|file| {
                file.library.is_some()
                    && file
                        .pending
                        .iter()
                        .any(|change| matches!(change, Change::MoveIn { id: i, .. } if *i == id))
            })
        };
        let lost: Vec<u64> = self
            .files
            .iter()
            .flat_map(|file| &file.pending)
            .filter_map(Change::move_out)
            .filter(|id| !self.delivered.contains(id) && !arriving(*id))
            .collect();
        // A delivered move whose leaving half is gone (written, or dropped by a reload) is done.
        let leaving: Vec<u64> = self
            .files
            .iter()
            .flat_map(|file| &file.pending)
            .filter_map(Change::move_out)
            .collect();
        self.delivered.retain(|id| leaving.contains(id));
        if lost.is_empty() {
            return false;
        }
        for file in &mut self.files {
            // An unloaded target keeps its pending changes; its half must not arrive later.
            file.pending
                .retain(|change| !matches!(change, Change::MoveIn { id, .. } if lost.contains(id)));
            let mut restored = Vec::new();
            file.pending.retain_mut(|change| {
                let Change::MoveOut {
                    index,
                    original,
                    edited,
                    id,
                    ..
                } = change
                else {
                    return true;
                };
                if !lost.contains(id) {
                    return true;
                }
                restored.push(original.description.clone());
                // The dialog's changes stay; without any, there is nothing to write.
                if original == edited {
                    return false;
                }
                let edit = Change::Edit {
                    index: *index,
                    original: original.clone(),
                    edited: edited.clone(),
                };
                *change = edit;
                true
            });
            if !restored.is_empty() {
                file.reload(self.editing.as_mut());
                file.error = Some(format!(
                    "Moving {} to another file failed, so it stays here.",
                    restored.join("; ")
                ));
            }
        }
        true
    }

    /// Moves the edit dialog's item, with its sub-items, to the open file at `target`. The dialog's
    /// fields are applied first, as Save does, and refused as Save refuses them. The target gets the
    /// edited item, as a top-level item without its `sub:`, and the sub-items (`Change::MoveIn`);
    /// the source loses the original item and its sub-items (`Change::MoveOut`), written only once
    /// the target has been written.
    fn move_item(&mut self, target: &Path) {
        if self.refuse_stale() {
            return;
        }
        // Through the fields, so the dialog's form can be borrowed beside the file.
        let active = self.active.as_deref();
        let Some(source) = self
            .files
            .iter()
            .find(|file| active.is_some_and(|path| file.is(path)))
        else {
            self.close_editor();
            return;
        };
        let from = source.path.clone();
        // Commit messages name both files by their tab labels: two files may share a file name.
        let from_name = source.name.clone();
        let target_file = self
            .files
            .iter()
            .find(|file| file.is(target) && file.library.is_some());
        let target_name = target_file.map(|file| file.name.clone());
        let (Some(form), Some(library)) = (&mut self.editing, source.library.as_ref()) else {
            self.close_editor();
            return;
        };
        let Some(target_name) = target_name.filter(|_| from != target) else {
            form.error = Some(format!(
                "{} is no longer open; choose another file.",
                file_name_of(target)
            ));
            form.confirm_move = None;
            return;
        };
        if let Some(broken) = target_file.and_then(OpenFile::broken_links) {
            form.error = Some(match broken {
                BrokenLinks::RepeatedUuids(_) => {
                    format!("{target_name} has items that share a uuid; fix them there first.")
                }
                BrokenLinks::Cycles(_) => {
                    format!("{target_name} has a link cycle; fix it there first.")
                }
                BrokenLinks::MissingParents(_) => {
                    format!(
                        "{target_name} has an item whose parent is not in it; fix it there first."
                    )
                }
            });
            form.confirm_move = None;
            return;
        }
        let Some(original) = library.items.get(form.index).cloned() else {
            self.close_editor();
            return;
        };
        let mut edited = original.clone();
        if let Err(e) = form.apply(&mut edited) {
            form.error = Some(e);
            return;
        }
        let Some(removing) = library.clone().remove_item(form.index) else {
            self.close_editor();
            return;
        };
        let mut items = removing.clone();
        if let Some(item) = items.iter_mut().find(|item| **item == original) {
            *item = edited.clone();
            // The parent stays in the source.
            item.sub = None;
        }
        let target_library = target_file.and_then(|file| file.library.as_ref());
        if target_library.is_some_and(|library| holds_uuid(library, &items)) {
            form.error = Some(format!(
                "{target_name} already holds an item with the uuid of one of these items; \
                 nothing was moved."
            ));
            form.confirm_move = None;
            return;
        }
        let index = form.index;
        let id = self.next_move;
        self.next_move += 1;
        self.close_editor();
        let arriving = Change::MoveIn {
            items,
            from: from_name,
            id,
        };
        if let Some(file) = find_file(&mut self.files, Some(target))
            && let Some(library) = &mut file.library
            && arriving.redo(library)
        {
            file.error = None;
            file.pending.push(arriving);
        }
        self.apply(Change::MoveOut {
            index,
            original,
            edited,
            removing,
            to: target_name,
            id,
        });
    }

    fn sync_now(&mut self, now: Instant) {
        self.sync_all(Trigger::User, now);
    }

    fn sync_all(&mut self, trigger: Trigger, now: Instant) {
        let keys: Vec<RepoKey> = self.repos.iter().map(|repo| repo.key.clone()).collect();
        for key in keys {
            self.queue_sync(&key, trigger, now);
        }
    }

    /// Once the app is left, writes the pending changes and queues one sync of each repository,
    /// after its last commit. What has to wait is done in a later pass, and the leave is reported
    /// as handled only with nothing left.
    fn leave_step(&mut self, now: Instant) {
        if self.handles.leave.take_asked() {
            self.leaving = Some(self.repos.iter().map(|repo| repo.key.clone()).collect());
        }
        let Some(mut keys) = self.leaving.take() else {
            return;
        };
        self.flush();
        keys.retain(|key| {
            let waiting = (self.files.iter())
                .any(|file| file.repo.as_ref() == Some(key) && !file.pending.is_empty());
            // A repository that is gone is left out by `queue_sync`.
            if !waiting {
                self.queue_sync(key, Trigger::Leaving, now);
            }
            waiting
        });
        if keys.is_empty() && self.files.iter().all(|file| file.pending.is_empty()) {
            self.handles.leave.handled();
        } else {
            self.leaving = Some(keys);
        }
    }

    /// Syncs each repository when the interval has passed since its last sync, and asks for a
    /// repaint when the next one is due, so the timer runs in a hidden or minimized window too.
    /// Not while the phone app is away: Android cuts its network.
    fn tick(&mut self, now: Instant) {
        let minutes = self.config.sync_interval_minutes;
        if minutes == 0 || self.handles.leave.away() {
            return;
        }
        let interval = Duration::from_secs(minutes.saturating_mul(60));
        let mut wait = None::<Duration>;
        let mut overdue = Vec::new();
        for repo in self.repos.iter().filter(|repo| repo.worker.has_remote()) {
            let next = match repo.last_sync.checked_add(interval) {
                None => continue,
                Some(due) if now < due => due - now,
                Some(_) => {
                    overdue.push(repo.key.clone());
                    interval
                }
            };
            wait = Some(wait.map_or(next, |wait| wait.min(next)));
        }
        for key in overdue {
            self.sync_repo(&key, now);
        }
        if let Some(wait) = wait {
            self.handles.ctx.request_repaint_after(wait);
        }
    }

    /// Applies the workers' finished jobs, then writes the changes that waited for them.
    fn sync_results(&mut self) {
        let results: Vec<_> = self
            .repos
            .iter_mut()
            .flat_map(|repo| {
                let key = repo.key.clone();
                repo.worker
                    .poll()
                    .into_iter()
                    .map(move |done| (key.clone(), done))
            })
            .collect();
        for (key, done) in results {
            self.handle(&key, done);
        }
        self.flush();
        // No open file is left for their results.
        for worker in &mut self.closing {
            worker.poll();
        }
        self.closing.retain(Worker::busy);
    }

    /// One job's result for the repository `key`: status, a reload of each file a pull changed,
    /// closing the repository's files on a conflict.
    fn handle(&mut self, key: &RepoKey, done: Done) {
        let Some(repo) = find_repo(&mut self.repos, Some(key)) else {
            // The repository stopped (a conflict, or its last file left) after the job.
            return;
        };
        match done {
            Done::Checked { file, found } => self.checked(&file, found),
            Done::Committed => {}
            Done::ArchiveState { file, state } => self.archive_state(&file, state),
            Done::Synced { changed } => {
                log::info!("sync: done");
                repo.status = None;
                if let Some(name) = self.repo_at(&key.root).map(|repo| repo.name.clone()) {
                    self.host_keys.remove(&name);
                }
                self.reload(&changed);
            }
            Done::NotSynced { failure, changed } => {
                // The failure's text can name the remote, so the log does not carry it.
                log::info!("sync: failed");
                let entry = self.repo_at(&key.root).cloned();
                if let Some(entry) = &entry {
                    self.keep_host_key(&entry.name, &failure);
                }
                let url = entry.as_ref().map(|entry| entry.url.as_str());
                let line = self.failure_line(url, &failure);
                if let Some(repo) = find_repo(&mut self.repos, Some(key)) {
                    repo.status = Some(format!("Not synced: {line}"));
                }
                // A pull that got through before the push failed.
                self.reload(&changed);
            }
            Done::NotCommitted { file, error } => {
                // An archive's outside changes are committed on their own, named by the archive.
                let archives = |open: &OpenFile| {
                    open.library
                        .as_ref()
                        .is_some_and(|library| library.archive_path() == file)
                };
                if let Some(file) = self
                    .files
                    .iter_mut()
                    .find(|open| open.is(&file) || archives(open))
                {
                    file.error = Some(format!("Not committed: {error}"));
                }
            }
            Done::Conflict => {
                log::info!("sync: conflict");
                for file in self
                    .files
                    .iter_mut()
                    .filter(|file| file.repo.as_ref() == Some(key))
                {
                    file.close_conflicted(self.mobile);
                }
                self.prune();
                if self.library().is_none() {
                    self.close_editor();
                }
            }
        }
    }

    /// Reads again every open file another program changed, so the list shows it; a
    /// synced one is checked as on open first (`OpenFile::recheck`). A file whose repository has a
    /// job outstanding waits for it, as its result may reload the file, and so does one being
    /// checked.
    fn reload_changed(&mut self) {
        for file in &mut self.files {
            let repo = find_repo(&mut self.repos, file.repo.as_ref());
            let busy = repo.as_ref().is_some_and(|repo| repo.worker.busy());
            if busy || file.checking || !file.changed_on_disk() || file.recheck(repo) {
                continue;
            }
            // Not while another rtm process writes it: the read could see half a file.
            let Some(path) = file.loaded_path() else {
                continue;
            };
            if let Ok(Some(_lock)) =
                try_lock_briefly(&self.handles.locks, &rtmsync::lock_target(&path))
            {
                file.reload(self.editing.as_mut());
            }
        }
    }

    /// Checks the open files for outside changes when the window gains the focus and, where
    /// `mobile` is off, every `DISK_CHECK` while it shows. A phone's files are its app's own, and
    /// the timer would draw frames while the app idles.
    fn watch_files(&mut self, ctx: &egui::Context, now: Instant) {
        let (focused, hidden) = ctx.input(|i| {
            let viewport = i.viewport();
            (
                i.focused,
                viewport.minimized == Some(true) || viewport.occluded == Some(true),
            )
        });
        let gained = focused && !self.focused;
        self.focused = focused;
        if hidden {
            return;
        }
        if gained || (!self.mobile && now >= self.next_disk_check) {
            self.reload_changed();
            self.next_disk_check = now + DISK_CHECK;
        }
        if !self.mobile && self.files.iter().any(|file| file.library.is_some()) {
            ctx.request_repaint_after(self.next_disk_check.saturating_duration_since(now));
        }
    }

    /// Reads the open files at `changed` again after a pull changed them (see `OpenFile::reload`).
    fn reload(&mut self, changed: &[PathBuf]) {
        let changed = |file: &&mut OpenFile| changed.iter().any(|path| file.is(path));
        for file in self.files.iter_mut().filter(changed) {
            file.reload(self.editing.as_mut());
        }
    }

    /// Whether the window shows the wait for the exit: a close request was held back.
    fn exit_held(&self) -> bool {
        self.exit.is_some_and(|exit| exit.held)
    }

    /// Runs the exit in the frames, so the window keeps painting while it waits. A close request
    /// starts it and is held back until `exit_step` is done; a second one stops the wait for the
    /// sync. Returns whether an exit is under way, when `logic` does nothing else, as `on_exit`
    /// does nothing else. An exit done in the frame it started is never held.
    fn exit_frame(&mut self, ctx: &egui::Context, now: Instant) -> bool {
        let close = ctx.input(|i| i.viewport().close_requested());
        if self.exit.is_none() && !close {
            return false;
        }
        let started = self.exit.is_some();
        let exit = self.exit.get_or_insert_with(|| Exit::new(now));
        if close && started {
            exit.sync_until = Some(now);
        }
        self.sync_results();
        if self.exit_step(now) {
            // The close request that ends the exit comes in the next frame.
            if !close {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else {
            if let Some(exit) = &mut self.exit {
                exit.held = true;
            }
            if close {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            // The limits and the lock retries advance in a hidden window too.
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        true
    }

    /// Moves the exit forward as far as it can without waiting and says whether it is done. The
    /// caller applies the workers' results first (`sync_results`), which also writes the changes
    /// that waited for them, and calls again until done. A job that changes are still waiting
    /// behind gets as long as a sync's network timeout, and so does a commit, even one queued with
    /// the last sync on the same worker: those changes are not in the file, or not committed,
    /// yet. Only a worker with nothing but syncs outstanding gets `Exit::sync_until`. The
    /// repositories' workers run at once, so one limit covers them all.
    fn exit_step(&mut self, now: Instant) -> bool {
        let mut exit = self.exit.unwrap_or_else(|| Exit::new(now));
        let done = loop {
            let waiting = match exit.step {
                ExitStep::Jobs | ExitStep::LastSync => self.repos.iter().any(|repo| {
                    let pending = self.files.iter().any(|file| {
                        file.repo.as_ref() == Some(&repo.key) && !file.pending.is_empty()
                    });
                    repo.worker.busy() && now < exit.limit(&repo.worker, pending)
                }),
                // A file locked out, or changes held behind a commit that will write them one by
                // one: the last sync is queued after every commit.
                ExitStep::Lock => {
                    let held = self.repos.iter().any(|repo| {
                        repo.worker.committing()
                            && self.files.iter().any(|file| {
                                file.repo.as_ref() == Some(&repo.key) && !file.pending.is_empty()
                            })
                    });
                    (held || self.files.iter().any(|file| file.locked_out.is_some()))
                        && now < exit.save_until
                }
                ExitStep::Closed => self
                    .closing
                    .iter()
                    .any(|worker| worker.busy() && now < exit.limit(worker, false)),
                ExitStep::Done => {
                    self.write_unlocked = false;
                    break true;
                }
            };
            if waiting {
                break false;
            }
            exit.step = match exit.step {
                ExitStep::Jobs => ExitStep::Lock,
                ExitStep::Lock if self.files.iter().any(|file| file.locked_out.is_some()) => {
                    // Past the wait for another process's write lock: written without it, as
                    // before the lock existed, and so is every change that follows, until the
                    // exit is done. In a rare case that overwrites another process's change,
                    // rather than losing the user's. No file is locked out after this, so the
                    // step is left after at most one more wait.
                    self.write_unlocked = true;
                    self.flush();
                    ExitStep::Lock
                }
                ExitStep::Lock => {
                    self.sync_all(Trigger::Leaving, now);
                    ExitStep::LastSync
                }
                ExitStep::LastSync => ExitStep::Closed,
                ExitStep::Closed | ExitStep::Done => ExitStep::Done,
            };
            exit.save_until = now + SAVE_TIMEOUT;
        };
        self.exit = Some(exit);
        done
    }

    /// Closes the edit dialog and forgets its item, so a later reload of the file does not touch
    /// a dialog opened on another item.
    fn close_editor(&mut self) {
        self.editing = None;
        if let Some(file) = self.file_mut() {
            file.edited = None;
            file.deleting = None;
            file.stale = false;
        }
    }

    /// Closes the edit dialog without a change and writes an archive held while it was open.
    fn cancel_edit(&mut self) {
        self.close_editor();
        self.flush();
    }

    /// Opens the edit dialog on the item at `index`, with the other open, loaded files to move it
    /// to.
    fn open_editor(&mut self, index: usize) {
        let targets = self.move_targets();
        let Some(file) = find_file(&mut self.files, self.active.as_deref()) else {
            return;
        };
        if file.broken_links().is_some() {
            return;
        }
        let Some(item) = file.library.as_ref().and_then(|l| l.items.get(index)) else {
            return;
        };
        let mut form = EditForm::new(index, item);
        form.targets = targets;
        self.editing = Some(form);
        file.edited = Some(item.clone());
        file.deleting = None;
        file.stale = false;
    }

    /// The other open files an item of the shown file can be moved to: the loaded ones without
    /// broken links.
    fn move_targets(&self) -> Vec<MoveTarget> {
        let active = self.active.as_deref();
        (self.files.iter())
            .filter(|file| file.library.is_some() && active.is_none_or(|path| !file.is(path)))
            .filter(|file| file.broken_links().is_none())
            .map(|file| MoveTarget {
                path: file.path.clone(),
                name: file.name.clone(),
            })
            .collect()
    }

    /// Refuses Save, Delete or Move when a pull changed the dialog's item or broke the links of its
    /// file; true when refused.
    fn refuse_stale(&mut self) -> bool {
        let Some(file) = self.file() else {
            return false;
        };
        let reason = match file.broken_links() {
            Some(BrokenLinks::RepeatedUuids(_)) => {
                "Items in this file share a uuid; close the dialog and fix them first."
            }
            Some(BrokenLinks::Cycles(_)) => {
                "Items in this file form a link cycle; close the dialog and fix it first."
            }
            Some(BrokenLinks::MissingParents(_)) => {
                "An item in this file names a parent that is not in it; close the dialog and fix \
                 it first."
            }
            None if file.stale => {
                "A sync changed this item, or the sub-items that go with it; close the dialog and \
                 open the item again."
            }
            None => return false,
        };
        if let Some(form) = &mut self.editing {
            form.error = Some(reason.to_owned());
        }
        true
    }

    /// The Git-or-Pijul question, while it is open. The answer is saved in the config.
    fn vcs_question(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(file) = self.file() else {
            return;
        };
        let Some(found) = file.choose_vcs.as_ref() else {
            return;
        };
        let name = file_name_of(&file.path);
        let mut answer = None;
        // Escape and the backdrop do nothing: the file waits for the answer.
        theme::question(
            ctx,
            p,
            "choose-vcs",
            "Git or Pijul?",
            &format!(
                "The folder of {name} holds both a Git and a Pijul repository. Choose the one to \
                 sync it through; the answer is remembered."
            ),
            |ui| {
                for vcs in found.iter().rev() {
                    let vcs = vcs_label(*vcs);
                    if theme::primary_button(ui, vcs).clicked() {
                        answer = Some(vcs.to_ascii_lowercase());
                    }
                }
                if theme::secondary_button(ui, "Don't sync").clicked() {
                    answer = Some(String::new());
                }
            },
        );
        match answer.as_deref() {
            None => {}
            Some("") => {
                if let Some(file) = self.file_mut() {
                    file.choose_vcs = None;
                }
            }
            Some(name) => {
                let file = self.file().and_then(OpenFile::loaded_path);
                if let Some(file) = file {
                    self.config.set_vcs(&file.to_string_lossy(), name);
                }
                self.save_config();
                self.connect();
            }
        }
    }

    fn sync_question(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(file) = self.file() else {
            return;
        };
        let Some((repo, question)) = &file.asking else {
            return;
        };
        let name = file_name_of(&file.path);
        let vcs = vcs_label(repo.vcs());
        let (title, text, yes, no) = match question {
            Question::Modified => (
                format!("Commit the changes to {name}?"),
                format!(
                    "{name} has changes that rtm did not commit. Commit them before syncing, or \
                     leave the file closed to commit or revert them yourself."
                ),
                "Commit them",
                "Don't open",
            ),
            Question::Untracked => (
                format!("Add {name} to {vcs}?"),
                format!(
                    "{name} is not in the {vcs} repository yet. Add it to sync it, or open it \
                     without sync; the app asks again next time."
                ),
                "Add it",
                "Not now",
            ),
        };
        let mut answer = None;
        // Escape and the backdrop do nothing: the file waits for the answer.
        theme::question(ctx, p, "sync-question", &title, &text, |ui| {
            if theme::primary_button(ui, yes).clicked() {
                answer = Some(true);
            }
            if theme::secondary_button(ui, no).clicked() {
                answer = Some(false);
            }
        });
        if let Some(yes) = answer {
            self.handle_sync_answer(yes);
        }
    }

    /// The question about the archive's outside changes, for the shown file only, so an
    /// automatic archive never switches tabs.
    fn archive_question(&mut self, ctx: &egui::Context, p: &Palette) {
        // The todo file's own question comes first.
        let Some(file) = self
            .file()
            .filter(|file| file.archive_asking && file.asking.is_none())
        else {
            return;
        };
        let Some(library) = &file.library else {
            return;
        };
        let name = file_name_of(&library.archive_path());
        let title = format!("Commit the changes to {name}?");
        let text = format!(
            "{name} has changes that rtm did not commit. Commit them before archiving, or archive \
             later."
        );
        let mut answer = None;
        // Escape and the backdrop do nothing: the archive waits for the answer.
        theme::question(ctx, p, "archive-question", &title, &text, |ui| {
            if theme::primary_button(ui, "Commit them").clicked() {
                answer = Some(true);
            }
            if theme::secondary_button(ui, "Not now").clicked() {
                answer = Some(false);
            }
        });
        if let Some(yes) = answer {
            self.answer_archive(yes);
        }
    }

    /// Asks for a file and loads it once the dialog returns (see `dialog_result`).
    #[cfg(not(target_os = "android"))]
    fn pick_file(&mut self, frame: &eframe::Frame) {
        // Matches the disabled menu entries.
        if self.dialog.is_some() {
            return;
        }
        let dialog = rfd::AsyncFileDialog::new()
            .add_filter("Text Files", &["txt"])
            .set_parent(frame)
            .pick_file();
        self.show_dialog(dialog, App::open_file);
    }

    /// Asks where to create a todo.txt, then creates it empty and opens it. The dialog has asked
    /// before returning an existing file, so that file is replaced.
    #[cfg(not(target_os = "android"))]
    fn new_file(&mut self, frame: &eframe::Frame) {
        if self.dialog.is_some() {
            return;
        }
        let dialog = rfd::AsyncFileDialog::new()
            .add_filter("Text Files", &["txt"])
            .set_file_name("todo.txt")
            .set_parent(frame)
            .save_file();
        self.show_dialog(dialog, App::create_file);
    }

    /// Waits for `dialog` on its own thread, so the window keeps repainting while it is open. The
    /// future is created on the UI thread, where macOS has to run the panel.
    #[cfg(not(target_os = "android"))]
    fn show_dialog(
        &mut self,
        dialog: impl Future<Output = Option<rfd::FileHandle>> + Send + 'static,
        then: OnPath,
    ) {
        let (send, receive) = mpsc::channel();
        let ctx = self.handles.ctx.clone();
        std::thread::spawn(move || {
            let path = pollster::block_on(dialog).map(|file| file.path().to_owned());
            let _ = send.send(path);
            ctx.request_repaint();
        });
        self.dialog = Some((receive, then));
    }

    /// Applies the file dialog's result once no item is being edited: opening a file shows its
    /// tab. Until then the result waits in the channel; closing the edit dialog repaints.
    fn dialog_result(&mut self) {
        if self.editing.is_some() {
            return;
        }
        let Some((receive, then)) = &self.dialog else {
            return;
        };
        let then = *then;
        match receive.try_recv() {
            Err(TryRecvError::Empty) => {}
            // A cancel, a failure (rfd logs it) or a dialog thread that died.
            Ok(None) | Err(TryRecvError::Disconnected) => self.dialog = None,
            Ok(Some(path)) => {
                self.dialog = None;
                then(self, &path);
            }
        }
    }

    /// Creates `path` empty and opens it. A file open in a tab is not replaced: its tab would keep
    /// the old items and write them back.
    #[cfg(not(target_os = "android"))]
    fn create_file(&mut self, path: &Path) {
        // `File::create` would write through the link, dangling or not.
        if let Err(e) = todotxt::refuse_symlink(path) {
            self.error = Some(e.to_string());
            return;
        }
        if let Ok(canonical) = resolve(path)
            && self
                .files
                .iter()
                .any(|file| file.library.is_some() && file.is(&canonical))
        {
            self.error = Some(format!(
                "{} is open; close its tab before replacing it.",
                canonical.display()
            ));
            return;
        }
        match std::fs::File::create(path) {
            Ok(_) => self.open_file(path),
            Err(e) => self.error = Some(format!("{}: {e}", path.display())),
        }
    }

    /// Shows `path`: the tab of the file when it is open (loading it again when it is not loaded,
    /// as the file lines ask), otherwise a new tab, kept in the config. Its sync starts.
    fn open_file(&mut self, path: &Path) {
        let library = match load_library(path) {
            Ok(library) => library,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        let name = library.file_name.clone();
        let canonical = PathBuf::from(&name);
        let connect = match self
            .files
            .iter_mut()
            .find(|file| file.resolves_to(&canonical))
        {
            Some(file) if file.library.is_some() => false,
            Some(file) => {
                self.config.rename(&file.path.to_string_lossy(), &name);
                file.path = canonical.clone();
                file.library = Some(library);
                file.error = None;
                file.conflict = None;
                true
            }
            None => {
                self.config.add_file(&name);
                self.files.push(OpenFile::loaded(library, None));
                true
            }
        };
        self.active = Some(canonical);
        if connect {
            self.connect();
        }
        self.config.set_active(&name);
        self.save_config();
    }

    /// Where the Files dialog's files live: `files` beside the config, which on a phone is the
    /// app's directory. Created by the first Create, never at start.
    fn files_dir(&self) -> PathBuf {
        self.config_path.with_file_name("files")
    }

    /// Where the clones of the config's repositories live, one directory each.
    fn repos_dir(&self) -> PathBuf {
        self.config_path.with_file_name("repos")
    }

    /// The directory of one place in the Files dialog: a repository's clone, or `files`.
    fn listed_dir(&self, repo: Option<&str>) -> PathBuf {
        match repo {
            Some(name) => self.repos_dir().join(name),
            None => self.files_dir(),
        }
    }

    /// The todo files in `dir`, each with the tab it is open in.
    fn rows_of(&self, dir: &Path) -> Vec<files::Row> {
        files::list(dir)
            .into_iter()
            .map(|name| {
                let tab = resolve(&dir.join(&name)).ok().and_then(|path| {
                    let open = self.files.iter().find(|file| file.resolves_to(&path));
                    open.map(|file| file.path.clone())
                });
                files::Row { name, tab }
            })
            .collect()
    }

    /// Lists the Files dialog's directories again.
    fn read_files(&mut self) {
        let rows = self.rows_of(&self.files_dir());
        let sections = (self.config.repos.iter())
            .map(|repo| {
                let dir = self.listed_dir(Some(&repo.name));
                files::Section {
                    name: repo.name.clone(),
                    url: repo.url.clone(),
                    rows: dir.is_dir().then(|| self.rows_of(&dir)),
                    removing: self.removing_files.contains(&repo.name)
                        || self.removing_repo.as_ref() == Some(&repo.name),
                    access: self.access.is_some() && access::kind_of(&repo.url).is_some(),
                }
            })
            .collect();
        if let Some(form) = &mut self.file_list {
            form.rows = rows;
            form.sections = sections;
        }
    }

    fn files_outcome(&mut self, outcome: files::Outcome) {
        if let Some(form) = &mut self.file_list {
            form.error = None;
        }
        match outcome {
            files::Outcome::Cancel => self.file_list = None,
            files::Outcome::Open { repo, name } => {
                let path = self.listed_dir(repo.as_deref()).join(name);
                self.open_listed(&path);
            }
            files::Outcome::Create { repo, typed } => {
                let name = match files::new_name(&typed) {
                    Ok(name) => name,
                    Err(e) => {
                        if let Some(form) = &mut self.file_list {
                            form.error = Some(e);
                        }
                        return;
                    }
                };
                let path = self.listed_dir(repo.as_deref()).join(name);
                match files::create(&path) {
                    Ok(()) => self.open_listed(&path),
                    Err(e) => {
                        if let Some(form) = &mut self.file_list {
                            form.error = Some(e);
                        }
                        self.read_files();
                    }
                }
            }
            files::Outcome::CloseTab(path) => {
                self.close(&path);
                // `close` leaves the tab, and the reason in the file's line when it has one.
                let error = self.files.iter().find(|file| file.is(&path)).map(|file| {
                    (file.error.clone())
                        .unwrap_or_else(|| format!("{} could not be closed yet.", file.name))
                });
                self.read_files();
                if let Some(form) = &mut self.file_list {
                    form.error = error;
                }
            }
            files::Outcome::AskRemove { repo, name } => {
                let archive = files::archive_of(&self.listed_dir(repo.as_deref()), &name);
                let archive = archive.exists().then(|| file_name_of(&archive));
                if let Some(form) = &mut self.file_list {
                    form.removing = Some(files::Removal::File {
                        repo,
                        name,
                        archive,
                    });
                }
            }
            files::Outcome::AskRemoveRepository(name) => self.ask_remove_repository(name),
            files::Outcome::Remove => {
                match (self.file_list.as_mut()).and_then(|form| form.removing.take()) {
                    Some(files::Removal::File {
                        repo: None, name, ..
                    }) => self.remove_file(&name),
                    Some(files::Removal::File {
                        repo: Some(repo),
                        name,
                        ..
                    }) => self.remove_repository_file(repo, name),
                    Some(files::Removal::Repository { name, .. }) => self.remove_repository(name),
                    None => {}
                }
            }
            files::Outcome::CancelRemove => {
                if let Some(form) = &mut self.file_list {
                    form.removing = None;
                }
            }
            files::Outcome::AddRepository => {
                self.setup = Some(SetupForm {
                    error: self.prepare_sign_in(),
                    ..SetupForm::default()
                });
            }
            files::Outcome::SetUpAgain(name) => {
                let listed = self.config.repos.iter().find(|repo| repo.name == name);
                if let Some(url) = listed.map(|repo| repo.url.clone()) {
                    self.setup = Some(SetupForm {
                        error: self.prepare_sign_in(),
                        ..SetupForm::again(name, url)
                    });
                }
            }
            files::Outcome::Clone => self.start_clone(),
            files::Outcome::CancelSetup => self.setup = None,
            files::Outcome::Access(name) => {
                let error = self.prepare_sign_in();
                if let Some(form) = &mut self.file_list {
                    form.access = Some(name);
                    form.error = error;
                    form.user.clear();
                    form.token = Secret::default();
                }
            }
            files::Outcome::CloseAccess => {
                if let Some(form) = &mut self.file_list {
                    form.access = None;
                    form.token = Secret::default();
                }
            }
            files::Outcome::TrustHost => self.trust_host(),
            files::Outcome::SaveToken => self.save_token(),
            files::Outcome::RemoveToken => self.remove_token(),
        }
    }

    /// Queues a task for the thread of `repos`, started if this is the first.
    fn queue(&mut self, task: Task) {
        self.background
            .get_or_insert_with(|| Background::start(self.handles.clone()))
            .queue(task);
    }

    /// Queues the clone the setup form asks for, or says in the form why there can be none.
    fn start_clone(&mut self) {
        let repos_dir = self.repos_dir();
        let Some(form) = &mut self.setup else {
            return;
        };
        let task = if self.config_error.is_some() {
            Err("The config could not be read, so the repository could not be saved.".to_owned())
        } else {
            let taken: Vec<&str> = (self.config.repos.iter())
                .map(|repo| repo.name.as_str())
                .collect();
            let has_default = self.identity.as_ref().is_some_and(Option::is_some);
            form.task(&repos_dir, &taken, has_default, self.own_identity)
        };
        match task {
            Ok(task) => {
                form.host_key = None;
                if self.access.as_ref().is_some_and(|access| !access.secure()) {
                    form.error = Some(SCREEN_LOCK_NEEDED.to_owned());
                    return;
                }
                form.error = None;
                form.cloning = true;
                let mut locked = false;
                if let Task::Clone { name, url, .. } = &task {
                    let kind = access::kind_of(url);
                    locked = kind == Some(CredentialKind::SshKey);
                    if let Some(access) = &self.access {
                        let secret = Secret(form.token.0.trim().to_owned());
                        let https = kind == Some(CredentialKind::Token);
                        let token = (https && !secret.0.is_empty()).then(|| Token {
                            url: url.clone(),
                            user: form.user.trim().to_owned(),
                            secret,
                        });
                        // A repository set up again may have a token saved.
                        locked |= token.is_some() || https && access.has_token(name);
                        access.set_clone_token(token);
                    }
                }
                if locked {
                    self.queue_unlocked(task);
                } else {
                    self.queue(task);
                }
            }
            Err(e) => form.error = Some(e),
        }
    }

    /// Gives the open Settings dialog the default identity, once it is read, where the app keeps
    /// it. Fields that are there already keep what was typed.
    fn fill_settings_identity(&mut self) {
        if self.own_identity
            && let Some(form) = &mut self.settings
            && form.identity.is_none()
            && let Some(default) = &self.identity
        {
            form.identity = Some(default.clone().unwrap_or(Identity {
                name: String::new(),
                email: String::new(),
            }));
        }
    }

    /// Applies the answers of the thread of `repos`.
    fn background_results(&mut self) {
        let answers = self.background.as_ref().map(Background::poll);
        for answer in answers.unwrap_or_default() {
            self.handle_repo_answer(answer);
        }
    }

    fn handle_repo_answer(&mut self, answer: Answer) {
        match answer {
            Answer::Identity(identity) => {
                self.identity = Some(identity);
                self.fill_settings_identity();
            }
            Answer::IdentityNotSaved(e) => {
                self.error = Some(format!("Could not save the name and email: {e}"));
            }
            Answer::Cloned {
                name,
                url,
                result: Ok(()),
            } => {
                self.setup = None;
                self.host_keys.remove(&name);
                self.config.add_repo(name.clone(), url);
                self.save_config();
                if let Some(access) = &self.access
                    && let Err(e) = access.keep_clone_token(&name)
                {
                    self.error = Some(format!("{name} was set up, but {e}"));
                }
                self.read_files();
                // Set only when a save failed; the dialog's backdrop covers the app line.
                if let Some(form) = &mut self.file_list {
                    form.error = self.error.take();
                }
            }
            Answer::Cloned {
                name,
                url,
                result: Err(failure),
            } => {
                if let Some(access) = &self.access {
                    access.set_clone_token(None);
                }
                let kind = access::kind_of(&url);
                let signs_in = self
                    .access
                    .as_ref()
                    .filter(|_| kind == Some(CredentialKind::SshKey));
                let token = self.access.is_some() && kind == Some(CredentialKind::Token);
                let line = match (&failure, signs_in) {
                    (Failure::NoCredentials, _) if token => CLONE_NO_TOKEN.to_owned(),
                    (Failure::Refused, _) if token => CLONE_TOKEN_REFUSED.to_owned(),
                    (Failure::Refused, Some(_)) => CLONE_KEY_REFUSED.to_owned(),
                    (Failure::HostKey(key), Some(access)) => {
                        let state = if access.changed(key) {
                            "has changed"
                        } else {
                            "is not trusted yet"
                        };
                        format!(
                            "the host key of {} {state}. Open Files to check it.",
                            key.host
                        )
                    }
                    _ => self.failure_line(Some(&url), &failure),
                };
                let signs_in = signs_in.is_some();
                self.clone_failed(&name, line);
                if let Failure::HostKey(key) = failure
                    && signs_in
                    && let Some(form) = &mut self.setup
                {
                    // The question stands in place of the line.
                    form.error = None;
                    form.host_key = Some(key);
                }
            }
            Answer::Unpushed { name, result } => {
                if let Some(files::Removal::Repository {
                    name: asked,
                    unpushed,
                    ..
                }) = (self.file_list.as_mut()).and_then(|form| form.removing.as_mut())
                    && *asked == name
                {
                    *unpushed = Some(result);
                }
            }
            Answer::Removed { name, result } => {
                self.removing_repo = None;
                let error = match result {
                    Ok(()) => {
                        self.host_keys.remove(&name);
                        self.config.remove_repo(&name);
                        self.save_config();
                        if let Some(access) = &self.access
                            && let Err(e) = access.remove_token(&name)
                        {
                            self.error =
                                Some(format!("{name} was removed, but its token was not: {e}"));
                        }
                        // Set only when a save or the token's removal failed.
                        self.error.take()
                    }
                    Err(e) => Some(format!("Could not remove {name}: {e}")),
                };
                self.removal_done(error);
            }
            Answer::FileRemoved { name, file, result } => {
                self.removing_files.retain(|repo| *repo != name);
                let error = match result {
                    Ok(None) => {
                        self.host_keys.remove(&name);
                        None
                    }
                    Ok(Some(failure)) => {
                        self.keep_host_key(&name, &failure);
                        let listed = self.config.repos.iter().find(|repo| repo.name == name);
                        let line = self.failure_line(listed.map(|repo| &*repo.url), &failure);
                        Some(format!(
                            "{file} was removed from {name}, but not synced: {line}"
                        ))
                    }
                    Err(e) => Some(e),
                };
                self.removal_done(error);
                // The sync may have changed open files of the clone.
                self.reload_changed();
            }
            Answer::Discarded { dir, result } => self.discarded(&dir, result),
        }
    }

    /// Opens the files a conflict in the repository in `dir` closed, once its local commits are
    /// gone, or says on their lines why they are not.
    fn discarded(&mut self, dir: &Path, result: Result<(), String>) {
        self.discarding = None;
        let closed =
            |file: &&mut OpenFile| file.conflict.as_ref().is_some_and(|key| key.root == dir);
        for file in self.files.iter_mut().filter(closed) {
            if let Err(e) = &result {
                file.error = Some(format!("Could not discard the changes: {e}"));
                continue;
            }
            file.conflict = None;
            match load_library(&file.path) {
                Ok(library) => {
                    file.seen = disk_state(&file.path);
                    file.library = Some(library);
                    file.error = None;
                    file.connect(&mut self.repos, &self.config, &self.handles);
                }
                Err(e) => file.error = Some(e),
            }
        }
        self.prune();
    }

    /// Lists the files again after a removal on the thread of `repos`, and shows why it, or the
    /// sync after it, failed: in the dialog, or on the app line once that is closed.
    fn removal_done(&mut self, error: Option<String>) {
        self.read_files();
        match &mut self.file_list {
            Some(form) => form.error = error,
            None => self.error = error.or(self.error.take()),
        }
    }

    /// Whether `path` is in the clone of the repository `name`.
    fn in_clone(&self, name: &str, path: &Path) -> bool {
        let repos = self.repos_dir();
        // The tabs hold resolved paths, and neither the clone nor `repos` need exist.
        let resolved = repos.parent().and_then(|dir| resolve(dir).ok());
        let resolved = resolved.map(|dir| dir.join("repos"));
        [Some(repos), resolved]
            .iter()
            .flatten()
            .any(|repos| path.starts_with(repos.join(name)))
    }

    /// Whether a file of the clone of the repository `name` has a tab, loaded or not.
    fn has_tab_in(&self, name: &str) -> bool {
        self.files
            .iter()
            .any(|file| self.in_clone(name, &file.path))
    }

    /// The file line on a phone for a file whose repository it does not have, as after a restore,
    /// instead of the load error, which names a path the user cannot browse to.
    fn not_on_phone(&self) -> Option<String> {
        let file = self.file()?;
        if !self.mobile || file.library.is_some() {
            return None;
        }
        let mut repos = self.config.repos.iter();
        let name = &repos
            .find(|repo| self.in_clone(&repo.name, &file.path))?
            .name;
        (!self.listed_dir(Some(name)).is_dir()).then(|| {
            format!(
                "{name}:{} is not on this phone. Set up its repository again under Files.",
                file_name_of(&file.path)
            )
        })
    }

    /// Whether the repository `name` can be removed now: its tabs are closed, no closed file's
    /// repository has a job outstanding, no other repository's removal is under way and none of its
    /// files is being removed.
    fn can_remove_repository(&self, name: &str) -> bool {
        self.removing_repo.is_none()
            && !self.removing_files.iter().any(|repo| repo == name)
            && !self.closing.iter().any(Worker::busy)
            && !self.has_tab_in(name)
    }

    /// Shows the question before a repository's removal and has its clone checked for commits that
    /// would be lost. A clone that is not on the phone holds none.
    fn ask_remove_repository(&mut self, name: String) {
        let listed = self.config.repos.iter().find(|repo| repo.name == name);
        let Some(url) = listed.map(|repo| repo.url.clone()) else {
            return;
        };
        let dir = self.listed_dir(Some(&name));
        let unpushed = (!dir.is_dir()).then_some(Ok(false));
        if unpushed.is_none() {
            self.queue(Task::CheckUnpushed {
                name: name.clone(),
                dir,
            });
        }
        if let Some(form) = &mut self.file_list {
            form.removing = Some(files::Removal::Repository {
                name,
                url,
                unpushed,
            });
        }
    }

    /// Queues the deletion of the clone of the repository `name`; its entry leaves the config once
    /// the clone is gone.
    fn remove_repository(&mut self, name: String) {
        // Again, as a tab may have come since the question was asked.
        if !self.can_remove_repository(&name) {
            return;
        }
        self.removing_repo = Some(name.clone());
        let dir = self.listed_dir(Some(&name));
        self.queue(Task::Remove { name, dir });
    }

    /// Queues the removal of the file `file` of the repository `name`, and its archive.
    fn remove_repository_file(&mut self, name: String, file: String) {
        let dir = self.listed_dir(Some(&name));
        if self.has_tab(&dir.join(&file)) {
            if let Some(form) = &mut self.file_list {
                form.error = Some(format!("{file} is open; close its tab first."));
            }
            return;
        }
        self.removing_files.push(name.clone());
        let locked =
            (self.config.repos.iter()).any(|repo| repo.name == name && self.uses_lock(repo));
        let task = Task::RemoveFile {
            name,
            dir,
            file,
            not_synced: None,
        };
        if locked {
            self.queue_unlocked(task);
        } else {
            self.queue(task);
        }
        self.read_files();
    }

    /// Whether the file at `path` has a tab.
    fn has_tab(&self, path: &Path) -> bool {
        resolve(path).is_ok_and(|path| self.files.iter().any(|file| file.resolves_to(&path)))
    }

    /// Removes the file `name` the Files dialog asked about, and its archive. Either way the list is
    /// read again and a failure is shown in the dialog.
    fn remove_file(&mut self, name: &str) {
        let error = self.delete_listed(name).err();
        self.read_files();
        if let Some(form) = &mut self.file_list {
            form.error = error;
        }
    }

    /// Deletes the file `name` of this phone and its archive under the write lock.
    fn delete_listed(&self, name: &str) -> Result<(), String> {
        let dir = self.files_dir();
        let path = dir.join(name);
        if self.has_tab(&path) {
            return Err(format!("{name} is open; close its tab first."));
        }
        todotxt::refuse_symlink(&path).map_err(|e| e.to_string())?;
        let _lock = match try_lock_briefly(&self.handles.locks, &rtmsync::lock_target(&path)) {
            Ok(Some(lock)) => lock,
            Ok(None) => return Err(format!("{name} is in use by another rtm program.")),
            Err(e) => return Err(format!("Cannot lock {}: {e}", path.display())),
        };
        files::delete(&dir, name)
    }

    /// Opens `path` for the Files dialog, which closes. A failure stays in the dialog's line: the
    /// app line is under its backdrop.
    fn open_listed(&mut self, path: &Path) {
        self.open_file(path);
        // `open_file` writes the app line also on success (the config save), so its result is
        // read from the shown tab.
        let opened = resolve(path).is_ok_and(|path| {
            self.file()
                .is_some_and(|file| file.library.is_some() && file.is(&path))
        });
        if opened {
            self.file_list = None;
            return;
        }
        let error = self.error.take();
        if let Some(form) = &mut self.file_list {
            form.error = error;
        }
        self.read_files();
    }

    /// Closes the tab of the open file at `path`: its pending changes are written and committed
    /// first, and its entry leaves the config. Refused while the edit dialog is open, while its
    /// check on open runs or its repository has a job outstanding, and when the write fails or
    /// does not happen (changes still pending).
    /// Closing the last open file of a repository syncs it once more, so its commits reach the
    /// remote.
    fn close(&mut self, path: &Path) {
        if !self
            .files
            .iter()
            .any(|file| file.is(path) && self.can_close(file))
        {
            return;
        }
        let Some(file) = self.files.iter_mut().find(|file| file.is(path)) else {
            return;
        };
        let repo = find_repo(&mut self.repos, file.repo.as_ref());
        // Closing is refused while the edit dialog is open, so there is no form to keep. Changes
        // still pending (waiting for a check after an outside change, for a file that could not
        // be read, or after a failed write) would be lost with the tab, so it stays.
        if !file.flush(repo, &mut self.delivered, None, false, &self.handles.locks)
            || file.checking
            || !file.pending.is_empty()
        {
            return;
        }
        let key = file.repo.clone();
        let loaded = file.library.is_some();
        let others =
            |other: &OpenFile| !other.is(path) && other.repo.is_some() && other.repo == key;
        if let Some(key) = &key
            && loaded
            && !self.files.iter().any(others)
        {
            self.queue_sync(key, Trigger::Leaving, Instant::now());
        }
        let Some(index) = self.files.iter().position(|file| file.is(path)) else {
            return;
        };
        let closed = self.files.remove(index);
        if self.active.as_deref() == Some(path) {
            // The tab to its right takes its place, else the one to its left.
            let next = self.files.get(index).or(self.files.last());
            self.active = next.map(|file| file.path.clone());
        }
        self.config.remove_file(&closed.path.to_string_lossy());
        if let Some(key) = &closed.repo
            && !self
                .files
                .iter()
                .any(|file| file.repo.as_ref() == Some(key))
            && let Some(at) = self.repos.iter().position(|repo| &repo.key == key)
        {
            let repo = self.repos.remove(at);
            if repo.worker.busy() {
                self.closing.push(repo.worker);
            }
        }
        if let Some(active) = &self.active {
            self.config.set_active(&active.to_string_lossy());
        }
        self.prune();
        self.save_config();
        // An unloaded file's pending move can no longer arrive (see `restore_lost_moves`).
        self.flush();
    }

    /// Whether `close` would close `file` now: not while the edit dialog is open, while its check
    /// on open runs, while its repository has a job outstanding, or while an item moved out of it
    /// waits for its target to be written.
    fn can_close(&self, file: &OpenFile) -> bool {
        self.editing.is_none()
            && !file.checking
            && self.repo_of(file).is_none_or(|repo| !repo.worker.busy())
            && !file.waits_for_move(&self.delivered)
    }

    /// Asks before closing the tab of `confirm_close`, so a stray click on its close button does
    /// not close it. Close tab waits, disabled, while `close` would refuse.
    fn close_question(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(path) = self.confirm_close.clone() else {
            return;
        };
        let Some(file) = self.files.iter().find(|file| file.is(&path)) else {
            self.confirm_close = None;
            return;
        };
        let closable = self.can_close(file);
        let reopen = if self.mobile { "Files" } else { "Load File" };
        let mut answer = None;
        let cancel = theme::question(
            ctx,
            p,
            "close-question",
            &format!("Close {}?", file.name),
            &format!(
                "The tab closes and the app no longer opens the file at start. The file itself \
                 stays where it is; {reopen} opens it again."
            ),
            |ui| {
                if ui
                    .add_enabled_ui(closable, |ui| theme::primary_button(ui, "Close tab"))
                    .inner
                    .clicked()
                {
                    answer = Some(true);
                }
                if theme::secondary_button(ui, "Cancel").clicked() {
                    answer = Some(false);
                }
            },
        );
        if cancel {
            answer = Some(false);
        }
        if let Some(yes) = answer {
            self.confirm_close = None;
            if yes {
                self.close(&path);
            }
        }
    }

    /// Asks before discarding the local commits of the repository that closed the file of
    /// `confirm_discard`.
    fn discard_question(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(path) = self.confirm_discard.clone() else {
            return;
        };
        let file = self.files.iter().find(|file| file.is(&path));
        let Some(key) = file.and_then(|file| file.conflict.clone()) else {
            self.confirm_discard = None;
            return;
        };
        let mut answer = None;
        let cancel = theme::question(
            ctx,
            p,
            "discard-question",
            "Discard the local changes?",
            &format!(
                "Every change in {} that was not synced is lost, and its files are set to the \
                 remote's version. This cannot be undone.",
                file_name_of(&key.root)
            ),
            |ui| {
                if theme::danger_button(ui, "Discard").clicked() {
                    answer = Some(true);
                }
                if theme::secondary_button(ui, "Cancel").clicked() {
                    answer = Some(false);
                }
            },
        );
        if cancel {
            answer = Some(false);
        }
        if let Some(yes) = answer {
            self.confirm_discard = None;
            if yes {
                self.discarding = Some(key.root.clone());
                self.queue(Task::Discard {
                    dir: key.root,
                    vcs: key.vcs,
                    file: path,
                });
            }
        }
    }

    /// Asks before a completion that takes sub-items too (`toggle`).
    fn complete_question(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(file) = self.file_mut() else {
            return;
        };
        // A conflict or a declined question closed the file under it.
        if file.library.is_none() {
            file.completion = None;
        }
        let Some(Change::Toggle { completing, .. }) = &file.completion else {
            return;
        };
        let title = complete_title(completing.len() - 1);
        let mut answer = None;
        let cancel = theme::question(
            ctx,
            p,
            "complete-question",
            &title,
            "Reopening the item later does not reopen them.",
            |ui| {
                if theme::primary_button(ui, "Complete").clicked() {
                    answer = Some(true);
                }
                if theme::secondary_button(ui, "Cancel").clicked() {
                    answer = Some(false);
                }
            },
        );
        if cancel {
            answer = Some(false);
        }
        if let Some(yes) = answer {
            self.answer_completion(yes);
        }
    }

    fn answer_completion(&mut self, yes: bool) {
        let change = self.file_mut().and_then(|file| file.completion.take());
        if let Some(change) = change.filter(|_| yes) {
            self.apply(change);
        }
        // Writes an archive held while the question was open.
        self.flush();
    }

    /// Shows the open file at `path`, a click on its tab; it is shown at the next start too.
    fn switch(&mut self, path: &Path) {
        if self.editing.is_some() {
            return;
        }
        if !self.files.iter().any(|file| file.is(path)) {
            return;
        }
        self.active = Some(path.to_owned());
        self.sub_item_mode = None;
        self.move_mode = None;
        self.config.set_active(&path.to_string_lossy());
        self.save_config();
    }

    /// Turns the label of the tab of `path` into a text field holding its name (its context
    /// menu's Rename tab).
    fn start_rename(&mut self, path: &Path) {
        if let Some(file) = self.files.iter().find(|file| file.is(path)) {
            self.renaming = Some((path.to_owned(), file.name.clone()));
        }
    }

    /// Applies how the edit of a name ended, or keeps `renaming` while it goes on.
    fn finish_rename(&mut self, renaming: Option<(PathBuf, String)>, end: Option<RenameEnd>) {
        match end {
            None => self.renaming = renaming,
            Some(RenameEnd::Keep) => {
                if let Some((path, text)) = renaming {
                    self.rename_tab(&path, &text);
                }
            }
            Some(RenameEnd::Cancel) => {}
        }
    }

    /// Labels the tab of `path` with `text`, trimmed, and keeps it as its entry's `name`; an
    /// empty name gives the file name back and clears `name`. An unchanged label writes nothing,
    /// so keeping the file name does not save it as a name. The file itself is not touched.
    fn rename_tab(&mut self, path: &Path, text: &str) {
        self.renaming = None;
        let name = text.trim();
        let Some(file) = self
            .files
            .iter_mut()
            .find(|file| file.is(path) && file.name != name)
        else {
            return;
        };
        file.name = if name.is_empty() {
            file_name_of(path)
        } else {
            name.to_owned()
        };
        self.config.set_name(
            &path.to_string_lossy(),
            Some(name).filter(|n| !n.is_empty()),
        );
        self.save_config();
    }

    /// Shows the first file (in tab order) with a question waiting, the Git-or-Pijul choice or the
    /// outside changes, unless a dialog is open or the shown file has one. Only `active` moves:
    /// the checks finish a few frames after startup, and nothing is written at startup.
    fn show_question(&mut self) {
        if self.modal_open() {
            return;
        }
        let waiting = |file: &OpenFile| file.choose_vcs.is_some() || file.asking.is_some();
        if let Some(file) = self.files.iter().find(|file| waiting(file)) {
            self.active = Some(file.path.clone());
        }
    }

    /// Writes the config; replaces the app line with the result.
    fn save_config(&mut self) {
        if self.config_error.is_some() {
            return;
        }
        self.error = self
            .config
            .save(&self.config_path)
            .err()
            .map(|e| format!("Could not save the config: {e}"));
    }

    /// Saves the Settings dialog's fields. A new interval takes effect at once (`tick` reads it);
    /// a change of `sync` reconnects once no repository has a job outstanding; turning the update
    /// check on or changing its channel checks at once.
    fn save_settings(&mut self) {
        let Some(form) = self.settings.take() else {
            return;
        };
        let sync = self.config.sync;
        let updates = (self.config.check_for_updates, self.config.beta());
        let rules = self.archive_rules();
        form.apply(&mut self.config);
        self.save_config();
        if let Some(identity) = form.new_identity()
            && self.identity.as_ref().and_then(Option::as_ref) != Some(&identity)
        {
            // Taken as written from now on, so a dialog opened meanwhile does not offer the old
            // one; the thread answers with what is in force.
            self.identity = Some(Some(identity.clone()));
            self.queue(Task::WriteIdentity(identity));
        }
        self.rearchive(&rules);
        if self.config.sync != sync {
            self.reconnect = true;
        }
        if (self.config.check_for_updates, self.config.beta()) != updates {
            self.updates
                .set(self.config.check_for_updates, Instant::now());
        }
    }

    /// Shows the open Settings dialog's theme, else the saved one: a click previews it, Cancel and
    /// Escape return to the saved one, and Save keeps it.
    fn apply_theme(&self, ctx: &egui::Context) {
        let wanted = match &self.settings {
            Some(form) => form.theme,
            None => theme::preference(&self.config.theme),
        };
        if wanted != ctx.options(|o| o.theme_preference) {
            ctx.set_theme(wanted);
            ctx.request_repaint();
        }
    }

    /// Each open file's archive rule, to tell which a save changed (`rearchive`).
    fn archive_rules(&self) -> Vec<(bool, u64)> {
        let rules = self.files.iter();
        rules.map(|f| self.config.archive_rule(&f.path)).collect()
    }

    /// Archives again at once the files whose rule changed since `before` (`archive_rules`).
    fn rearchive(&mut self, before: &[(bool, u64)]) {
        let after = self.archive_rules();
        for ((file, before), after) in self.files.iter_mut().zip(before).zip(after) {
            if *before != after {
                file.archived_at = None;
            }
        }
    }

    /// Opens the archive settings of the open file at `path`. For a synced file, the archive's
    /// state is checked again, so the dialog can say whether the repository ignores it.
    fn open_archive_settings(&mut self, path: &Path) {
        let Some(file) = find_file(&mut self.files, Some(path)) else {
            return;
        };
        let archive = TodoLibrary::new(file.path.to_string_lossy().into_owned()).archive_path();
        if file.library.is_some()
            && let Some(repo) = find_repo(&mut self.repos, file.repo.as_ref())
        {
            repo.worker
                .archive_state(file.path.clone(), archive.clone());
        }
        let form = ArchiveForm::new(&self.config, &file.path, &file.name, archive);
        self.archive_settings = Some(form);
    }

    /// Saves a file's archive settings; a new rule archives it at once.
    fn save_archive_settings(&mut self) {
        let Some(form) = self.archive_settings.take() else {
            return;
        };
        let rules = self.archive_rules();
        form.apply(&mut self.config);
        self.save_config();
        self.rearchive(&rules);
    }

    /// The VCS ignoring the archive of the open file at `path`, as its last check found.
    fn archive_ignored_by(&self, path: &Path) -> Option<&'static str> {
        let file = self.files.iter().find(|file| file.is(path))?;
        if file.archive_ignored != Some(true) {
            return None;
        }
        file.repo.as_ref().map(|repo| vcs_label(repo.vcs))
    }

    /// Starts or stops sync after Settings changed `sync`, once no job is outstanding: a running
    /// job's result (a pull that changed the file, a conflict) must not be lost, and the pending
    /// changes have been written by then.
    fn reconnect_when_idle(&mut self) {
        if self.reconnect && !self.busy() {
            self.reconnect = false;
            self.connect_all();
        }
    }

    /// Whether a modal is open; the menu's shortcuts are inactive then.
    fn modal_open(&self) -> bool {
        self.editing.is_some()
            || self.settings.is_some()
            || self.archive_settings.is_some()
            || self.file_list.is_some()
            || self.chooser
            || self.about
            || self.confirm_close.is_some()
            || self.confirm_discard.is_some()
            || self.file().is_some_and(|file| {
                file.choose_vcs.is_some()
                    || file.asking.is_some()
                    || file.archive_asking
                    || file.completion.is_some()
            })
    }

    /// Does what a click on a tab, its close button or its menu asked for.
    fn tab_action(&mut self, action: TabAction, ctx: &egui::Context, frame: &eframe::Frame) {
        match action {
            TabAction::Switch(path) => self.switch(&path),
            TabAction::Close(path) => self.confirm_close = Some(path),
            TabAction::Rename(path) => self.start_rename(&path),
            TabAction::ArchiveSettings(path) => self.open_archive_settings(&path),
            TabAction::Menu(action) => self.menu_action(action, ctx, frame),
        }
    }

    fn menu_action(&mut self, action: MenuAction, ctx: &egui::Context, frame: &eframe::Frame) {
        match action {
            #[cfg(not(target_os = "android"))]
            MenuAction::NewFile => self.new_file(frame),
            #[cfg(not(target_os = "android"))]
            MenuAction::LoadFile => self.pick_file(frame),
            // The menu offers neither on Android.
            #[cfg(target_os = "android")]
            MenuAction::NewFile | MenuAction::LoadFile => _ = frame,
            MenuAction::Files => {
                self.file_list = Some(FilesForm::default());
                self.read_files();
                if self.identity.is_none() {
                    self.queue(Task::ReadIdentity);
                }
            }
            MenuAction::Archive => {
                if let Some(path) = self.active.clone() {
                    self.archive(&path, Instant::now());
                }
            }
            MenuAction::Settings => {
                self.settings = Some(SettingsForm::new(&self.config));
                self.fill_settings_identity();
                if self.own_identity && self.identity.is_none() {
                    self.queue(Task::ReadIdentity);
                }
            }
            MenuAction::About => self.about = true,
            // Through the normal close, so the exit writes, commits and syncs.
            MenuAction::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    /// The menu entry whose shortcut was pressed, unless a modal is open. While the window shows
    /// the wait for the exit, only Quit, which is a second close request.
    fn shortcut(&self, ctx: &egui::Context) -> Option<MenuAction> {
        if self.mobile {
            return None;
        }
        let held = self.exit_held();
        if self.modal_open() && !held {
            return None;
        }
        ctx.input_mut(|i| {
            [
                (NEW_FILE, MenuAction::NewFile),
                (LOAD_FILE, MenuAction::LoadFile),
                (SETTINGS, MenuAction::Settings),
                (QUIT, MenuAction::Quit),
            ]
            .into_iter()
            .filter(|(_, action)| !held || matches!(action, MenuAction::Quit))
            .find(|(shortcut, _)| i.consume_shortcut(shortcut))
            .map(|(_, action)| action)
        })
    }

    /// The four view settings, saved as soon as one changes. Returns whether one did.
    fn filters(&mut self, ui: &mut Ui, p: &Palette) -> bool {
        let mut changed = false;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.spacing_mut().icon_width = 16.0;
            ui.spacing_mut().icon_spacing = 8.0;
            // egui's light theme draws the box with no border, nearly invisible on white; give it
            // the grey outline of a native checkbox.
            let widgets = &mut ui.visuals_mut().widgets;
            for state in [&mut widgets.inactive, &mut widgets.hovered] {
                state.bg_fill = p.input_bg;
                state.bg_stroke = Stroke::new(1.0, p.done_text);
            }
            let config = &mut self.config;
            for (value, label) in [
                (&mut config.show_completed_items, "Show completed items"),
                (&mut config.show_future_items, "Show future items"),
                (&mut config.hide_no_date, "Hide items without due date"),
                (&mut config.reverse_sort, "Reverse sort order"),
            ] {
                changed |= ui
                    .checkbox(value, RichText::new(label).size(12.6))
                    .changed();
            }
        });
        if changed {
            self.save_config();
        }
        changed
    }

    /// Returns whether a view setting or a tag was chosen, or the filter cleared.
    fn sidebar(&mut self, ui: &mut Ui, p: &Palette) -> bool {
        ui.spacing_mut().item_spacing.y = 16.0;
        Frame::new()
            .fill(p.info_bg)
            .corner_radius(6.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let name = self
                    .file()
                    .map_or("No file loaded".into(), |file| file.path.to_string_lossy());
                // Breaks anywhere, since a path has no spaces to wrap at.
                let mut job = LayoutJob::single_section(
                    name.into_owned(),
                    TextFormat::simple(egui::FontId::proportional(11.9), p.muted),
                );
                job.wrap.break_anywhere = true;
                ui.add(egui::Label::new(job));
            });
        // A finger's rows are too tall to keep the view settings still, so they scroll with the
        // tags.
        let touch = theme::touch(ui);
        let mut chosen = !touch && self.filters(ui, p);
        let count = self.library().map_or(0, TodoLibrary::item_count);
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.label(
                RichText::new(format!("Total items: {count}"))
                    .size(11.9)
                    .color(p.muted),
            );
            // Above the footer, which is laid out first, so a long list scrolls instead of
            // pushing it off the panel.
            chosen |= ui
                .with_layout(Layout::top_down(Align::Min), |ui| {
                    if !touch {
                        return self.tags(ui, p, true);
                    }
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, true])
                        .show(ui, |ui| self.filters(ui, p) | self.tags(ui, p, false))
                        .inner
                })
                .inner;
        });
        chosen
    }

    /// The sidebar in a narrow window: the panel's look in a modal at the left edge of `below`,
    /// the area the top panels leave, over the list. A choice, Escape and a click outside close it.
    fn sidebar_over_list(&mut self, ctx: &egui::Context, p: &Palette, below: egui::Rect) {
        let id = egui::Id::unique("sidebar-over-list");
        let area = egui::Modal::default_area(id)
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(0.0, below.top()));
        let modal = egui::Modal::new(id)
            .area(area)
            .frame(Frame::new().fill(p.panel).inner_margin(16.0))
            .backdrop_color(theme::BACKDROP)
            .show(ctx, |ui| {
                // The panel's 220 px less its margins. The height is set, since the footer is laid
                // out from the bottom and an area that sizes itself has none.
                ui.set_width(188.0);
                ui.set_height((below.height() - 32.0).max(0.0));
                let chosen = self.sidebar(ui, p);
                let edge = ui.max_rect().expand(16.0);
                ui.painter().vline(
                    edge.right() - 0.5,
                    edge.y_range(),
                    Stroke::new(1.0, p.border),
                );
                chosen
            });
        if modal.inner || modal.should_close() {
            self.sidebar_open = false;
        }
    }

    /// A tag gone from the shown file (deleted, or removed by a pull) leaves its selection, so
    /// the list is never filtered by a tag the sidebar does not show. Runs every frame, as the
    /// sidebar may be hidden.
    fn prune_selection(&mut self) {
        let Some(file) = find_file(&mut self.files, self.active.as_deref()) else {
            return;
        };
        if file.projects.is_empty() && file.contexts.is_empty() {
            return;
        }
        let Some(library) = &file.library else {
            return;
        };
        let projects = library.projects();
        let contexts = library.contexts();
        let listed = |names: &[&str], name: &str| names.iter().any(|n| same_tag(n, name));
        let project_names: Vec<&str> = projects.iter().map(|(t, _)| t.name.as_str()).collect();
        let context_names: Vec<&str> = contexts.iter().map(|(t, _)| t.name.as_str()).collect();
        file.projects.retain(|t| listed(&project_names, &t.name));
        file.contexts.retain(|t| listed(&context_names, &t.name));
    }

    /// The shown file's projects and contexts that have open items (all of them while done items
    /// are shown, and the selected ones) with their open-item counts, in sections
    /// whose collapsed state is saved like the view settings. A click on a tag toggles it in the
    /// shown file's selection, which filters the list; Clear filter empties it. Returns whether
    /// one of those happened; a click on a section header is not a choice.
    fn tags(&mut self, ui: &mut Ui, p: &Palette, scroll: bool) -> bool {
        // The file, not `file_mut`, so the config stays borrowable beside it.
        let Some(file) = find_file(&mut self.files, self.active.as_deref()) else {
            return false;
        };
        let Some(library) = &file.library else {
            return false;
        };
        let projects = library.projects();
        let contexts = library.contexts();
        // Tags without an open item are left out, unless done items are shown or the tag is
        // selected, so completing an item never changes the filter under the user.
        let all = self.config.show_completed_items;
        let projects: Vec<_> = (projects.into_iter())
            .filter(|(t, n)| {
                all || *n > 0 || file.projects.iter().any(|s| same_tag(&s.name, &t.name))
            })
            .collect();
        let contexts: Vec<_> = (contexts.into_iter())
            .filter(|(t, n)| {
                all || *n > 0 || file.contexts.iter().any(|s| same_tag(&s.name, &t.name))
            })
            .collect();
        let project_rows: Vec<_> = (projects.iter())
            .map(|(t, n)| {
                (
                    t.to_string(),
                    *n,
                    file.projects.iter().any(|s| same_tag(&s.name, &t.name)),
                )
            })
            .collect();
        let context_rows: Vec<_> = (contexts.iter())
            .map(|(t, n)| {
                (
                    t.to_string(),
                    *n,
                    file.contexts.iter().any(|s| same_tag(&s.name, &t.name)),
                )
            })
            .collect();
        let count = file.projects.len() + file.contexts.len();
        let config = &mut self.config;
        let (mut collapsed, mut clear) = (false, false);
        let (mut project, mut context) = (None, None);
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .vscroll(scroll)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                if count > 0 {
                    let label = RichText::new(format!("Clear filter ({count})")).size(12.6);
                    clear = ui.button(label).clicked();
                }
                let (header, tag) = tag_section(
                    ui,
                    p,
                    "Projects",
                    &project_rows,
                    p.project,
                    &mut config.projects_collapsed,
                );
                (collapsed, project) = (header, tag);
                let (header, tag) = tag_section(
                    ui,
                    p,
                    "Contexts",
                    &context_rows,
                    p.context,
                    &mut config.contexts_collapsed,
                );
                (collapsed, context) = (collapsed || header, tag);
            });
        if clear {
            file.projects.clear();
            file.contexts.clear();
        }
        if let Some(i) = project {
            toggle_tag(&mut file.projects, &projects[i].0, |t| &t.name);
        }
        if let Some(i) = context {
            toggle_tag(&mut file.contexts, &contexts[i].0, |t| &t.name);
        }
        if collapsed {
            self.save_config();
        }
        clear || project.is_some() || context.is_some()
    }

    /// Completes or reopens the item at `index`. A completion that takes sub-items too is kept
    /// for `complete_question` instead.
    fn toggle(&mut self, index: usize) {
        let Some(library) = self.library() else {
            return;
        };
        let Some(item) = library.items.get(index).cloned() else {
            return;
        };
        let completing = if item.done {
            Vec::new()
        } else {
            completion_takes(library, index)
        };
        let asks = completing.len() > 1;
        let change = Change::Toggle {
            index,
            item,
            seed: Uuid::new_v4(),
            completing,
        };
        match self.file_mut() {
            Some(file) if asks && file.broken_links().is_none() => {
                file.completion = Some(change);
            }
            _ => self.apply(change),
        }
    }

    /// The input is cleared only when the item was added; blank input does nothing.
    fn add_item(&mut self) {
        let text = self.new_item.trim();
        if text.is_empty() {
            return;
        }
        if self.library().is_none() {
            self.error = Some("Please load a file first".to_owned());
            return;
        }
        // `apply` would drop the item and the input below would be cleared.
        if self
            .file()
            .is_some_and(|file| file.broken_links().is_some())
        {
            return;
        }
        match text.parse::<TodoItem>() {
            Ok(item) => {
                let checked = item
                    .check_links(None)
                    .map_err(|e| e.to_string())
                    .and_then(|()| item.check_dates().map_err(|e| e.to_string()));
                match checked {
                    Ok(()) => {
                        match self.sub_item_parent() {
                            Some(parent) => self.add_sub_item(parent, item),
                            None => self.apply(Change::Add(item)),
                        }
                        self.new_item.clear();
                    }
                    Err(e) => self.error = Some(format!("Could not add the item: {e}")),
                }
            }
            Err(e) => self.error = Some(format!("Could not parse the item: {e}")),
        }
    }

    /// Adds `item` as a sub-item of the item at `parent`, which gets its `uuid:` with the first
    /// one. The mode goes on with the parent as it is then.
    fn add_sub_item(&mut self, parent: usize, item: TodoItem) {
        let Some(above) = self.library().and_then(|library| library.items.get(parent)) else {
            return;
        };
        let above = above.clone();
        // Made here, so redoing the change on the file a pull brought writes the same uuid.
        let uuid = above.uuid.unwrap_or_else(Uuid::new_v4);
        let mut linked = above.clone();
        linked.uuid = Some(uuid);
        self.apply(Change::AddSub {
            index: parent,
            parent: above,
            item,
            uuid,
        });
        // Not read back from the list: applying may have reloaded it, and `sub_item_parent` ends
        // the mode when this item is not there.
        if let Some(mode) = &mut self.sub_item_mode {
            mode.item = linked;
        }
    }

    /// Makes the open sub-item at `index` of the shown file a top-level item, with its own
    /// sub-items; anything else changes nothing, a file with broken links included.
    fn make_top_level(&mut self, index: usize) {
        let Some(file) = self.file().filter(|file| file.broken_links().is_none()) else {
            return;
        };
        let item = file.library.as_ref().and_then(|l| l.items.get(index));
        let Some(item) = item.filter(|item| !item.done && item.sub.is_some()) else {
            return;
        };
        let item = item.clone();
        // The sub-item mode on this item goes on, as after saving an edit of it.
        let mut moved = item.clone();
        moved.sub = None;
        if let Some(mode) = &mut self.sub_item_mode
            && mode.parent == index
            && mode.item == item
        {
            mode.item = moved;
        }
        self.apply(Change::SetParent {
            index,
            item,
            parent: None,
        });
    }

    /// Hides the sub-items of the item at `index` of the shown file, or shows them again. An item
    /// without a `uuid:` has no sub-items and changes nothing.
    fn toggle_collapsed(&mut self, index: usize) {
        let Some(file) = self.file_mut() else {
            return;
        };
        let item = file.library.as_ref().and_then(|l| l.items.get(index));
        let Some(uuid) = item.and_then(|item| item.uuid) else {
            return;
        };
        if !file.collapsed.remove(&uuid) {
            file.collapsed.insert(uuid);
        }
    }

    /// Starts the sub-item mode on the open item at `index` of the shown file; anything else
    /// leaves the mode as it is.
    fn start_sub_items(&mut self, index: usize) {
        let Some(file) = self.file() else {
            return;
        };
        let item = file.library.as_ref().and_then(|l| l.items.get(index));
        let Some(item) = item.filter(|item| !item.done && file.broken_links().is_none()) else {
            return;
        };
        let mode = SubItemMode {
            path: file.path.clone(),
            parent: index,
            item: item.clone(),
            focus: true,
        };
        // The new sub-items show under their parent.
        if let (Some(uuid), Some(file)) = (item.uuid, self.file_mut()) {
            file.collapsed.remove(&uuid);
        }
        self.sub_item_mode = Some(mode);
    }

    /// The index of `item` in the shown file when that is `path`, loaded, and still holds the item
    /// as it was (`find_item`), as the modes of the add row and of the list need it.
    fn find_in_shown(&self, path: &Path, index: usize, item: &TodoItem) -> Option<usize> {
        let file = self.file().filter(|file| file.is(path))?;
        let library = file.library.as_ref()?;
        find_item(&library.items, index, item)
    }

    /// Starts the pick mode on the open item at `index` of the shown, loaded file; anything else
    /// leaves the modes as they are. A pick ends the sub-item mode: one mode at a time. A `drag`
    /// leaves it on, does not start while a mode is on, and ends with egui's drag.
    fn start_move(&mut self, index: usize, drag: bool) {
        if drag && self.move_mode.is_some() {
            return;
        }
        let Some(file) = self.file().filter(|file| file.broken_links().is_none()) else {
            return;
        };
        let item = file.library.as_ref().and_then(|l| l.items.get(index));
        let Some(item) = item.filter(|item| !item.done) else {
            return;
        };
        self.move_mode = Some(MoveMode {
            path: file.path.clone(),
            index,
            item: item.clone(),
            drag,
        });
        if !drag {
            self.sub_item_mode = None;
        }
    }

    /// The index of the moved item, or `None` after ending the mode when it no longer holds:
    /// another file is shown, the file is not loaded or has broken links, or the item is not there
    /// as it was (completed, edited, deleted or moved away). Run every frame and before every
    /// pick.
    fn moved_item(&mut self) -> Option<usize> {
        let mode = self.move_mode.as_ref()?;
        let sound = self
            .file()
            .is_some_and(|file| file.broken_links().is_none());
        let found = sound
            .then(|| self.find_in_shown(&mode.path, mode.index, &mode.item))
            .flatten();
        match found {
            Some(index) => {
                if let Some(mode) = &mut self.move_mode {
                    mode.index = index;
                }
            }
            None => self.move_mode = None,
        }
        found
    }

    /// Ends the pick mode and moves the moved item under the item at `parent`. A row the library
    /// does not list as a possible parent changes nothing and leaves the mode on; the present
    /// parent changes nothing and ends it.
    fn pick_parent(&mut self, parent: usize) {
        let Some(index) = self.moved_item() else {
            return;
        };
        let Some(library) = self.library() else {
            return;
        };
        if !library.possible_parents(index).contains(&parent) {
            return;
        }
        let (item, above) = (library.items[index].clone(), library.items[parent].clone());
        self.move_mode = None;
        // Two missing uuids are not equal: a top-level item under a parent without one is a move.
        if above.uuid.is_some() && item.sub == above.uuid {
            return;
        }
        // A drop that moves an item ends "Sub-item of X"; a pick has ended it already.
        self.sub_item_mode = None;
        // Made here, so redoing the change on the file a pull brought writes the same uuid.
        let uuid = above.uuid.unwrap_or_else(Uuid::new_v4);
        self.apply(Change::SetParent {
            index,
            item,
            parent: Some((parent, above, uuid)),
        });
    }

    /// The index of the mode's parent, or `None` after ending the mode when it no longer holds:
    /// another file is shown or the file is not loaded, or the parent is not there as it was
    /// (completed, edited, deleted or moved away). Run every frame and before every add.
    fn sub_item_parent(&mut self) -> Option<usize> {
        let mode = self.sub_item_mode.as_ref()?;
        let found = self.find_in_shown(&mode.path, mode.parent, &mode.item);
        match found {
            Some(index) => {
                if let Some(mode) = &mut self.sub_item_mode {
                    mode.parent = index;
                }
            }
            None => self.sub_item_mode = None,
        }
        found
    }

    /// Greyed out while `blocked`, and while no loaded file is shown, since there is nothing to
    /// add to.
    fn add_row(&mut self, ui: &mut Ui, p: &Palette, blocked: bool) {
        let mut submit = false;
        let loaded = self.library().is_some();
        // A drag shows no line and greys nothing: the pointer is busy.
        let picking_mode = self.move_mode.as_ref().filter(|mode| !mode.drag);
        let picking = picking_mode.is_some();
        // The line above the input: the mode it is in, the cross's name, and whether it is live.
        let line = match (picking_mode, &self.sub_item_mode) {
            (Some(mode), _) => Some((
                format!("Click the new parent of {}", mode.item.description),
                "Stop picking a parent",
                true,
            )),
            (None, Some(mode)) => Some((
                format!("Sub-item of {}", mode.item.description),
                "Stop adding sub-items",
                loaded && !blocked,
            )),
            (None, None) => None,
        };
        if let Some((text, name, enabled)) = line {
            let mut stop = false;
            ui.horizontal(|ui| {
                if !enabled {
                    ui.disable();
                }
                // Room for the cross after the text, which is cut to what is left.
                let close = theme::hit_size(ui, egui::Vec2::splat(16.0)).x;
                let room = ui.available_width() - close - ui.spacing().item_spacing.x;
                ui.scope(|ui| {
                    ui.set_max_width(room);
                    let text = RichText::new(text).size(11.9).color(p.muted);
                    ui.add(egui::Label::new(text).truncate());
                });
                stop = theme::close_button(ui, p, name, true).clicked();
            });
            ui.add_space(6.0);
            if stop && picking {
                self.move_mode = None;
            } else if stop {
                self.sub_item_mode = None;
            }
        }
        // Top-aligned: a centred cross axis would centre the row in all the space below it.
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if !loaded || blocked || picking {
                ui.disable();
            }
            // Lines the button up with the input.
            ui.spacing_mut().interact_size.y = if theme::touch(ui) { theme::TOUCH } else { 38.0 };
            submit |= theme::success_button(ui, "Add").clicked();
            let input = theme::text_input(
                ui,
                p,
                &mut self.new_item,
                "New item (e.g., (A) Task due:2024-01-15 +Project @context)",
                10,
                theme::BLUE,
            );
            if let Some(mode) = &mut self.sub_item_mode
                && mode.focus
            {
                input.request_focus();
                mode.focus = false;
            }
            // Enter ends the edit and drops focus; give it back for the next item.
            if input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                submit = true;
                input.request_focus();
            }
        });
        ui.add_space(16.0 - ui.spacing().item_spacing.y);
        if submit {
            self.add_item();
        }
    }

    /// An invalid field keeps the dialog open with the reason; nothing changes.
    fn save_edit(&mut self) {
        if self.refuse_stale() {
            return;
        }
        let active = self.active.as_deref();
        let file = self
            .files
            .iter()
            .find(|file| active.is_some_and(|path| file.is(path)));
        let library = file.and_then(|file| file.library.as_ref());
        let (Some(form), Some(library)) = (&mut self.editing, library) else {
            self.close_editor();
            return;
        };
        let Some(original) = library.items.get(form.index).cloned() else {
            self.close_editor();
            return;
        };
        let mut edited = original.clone();
        if let Err(e) = form.apply(&mut edited) {
            form.error = Some(e);
            return;
        }
        let index = form.index;
        self.close_editor();
        // Editing the parent does not end the mode.
        let parent =
            (self.sub_item_mode.as_mut()).filter(|m| m.parent == index && m.item == original);
        if let Some(mode) = parent {
            mode.item = edited.clone();
        }
        self.apply(Change::Edit {
            index,
            original,
            edited,
        });
    }

    /// Shows the delete confirmation with the number of sub-items the delete would take, counted by
    /// removing from a copy so it is exactly what `delete_item` will remove.
    fn ask_delete(&mut self) {
        let Some(file) = find_file(&mut self.files, self.active.as_deref()) else {
            return;
        };
        let (Some(form), Some(library)) = (&mut self.editing, &file.library) else {
            self.close_editor();
            return;
        };
        match library.clone().remove_item(form.index) {
            Some(removed) => {
                form.confirm_delete = Some(removed.len() - 1);
                form.confirm_move = None;
                file.deleting = Some(removed);
            }
            None => self.close_editor(),
        }
    }

    /// Shows the move confirmation for `target`, with the number of sub-items the move would take,
    /// counted as `ask_delete` counts them; a pull that changes them makes the dialog stale.
    fn ask_move(&mut self, target: MoveTarget) {
        let Some(file) = find_file(&mut self.files, self.active.as_deref()) else {
            return;
        };
        let (Some(form), Some(library)) = (&mut self.editing, &file.library) else {
            self.close_editor();
            return;
        };
        match library.clone().remove_item(form.index) {
            Some(removed) => {
                form.confirm_move = Some(ConfirmMove {
                    target,
                    sub_items: removed.len() - 1,
                });
                form.confirm_delete = None;
                file.deleting = Some(removed);
            }
            None => self.close_editor(),
        }
    }

    fn delete_item(&mut self) {
        if self.refuse_stale() {
            return;
        }
        let (Some(form), Some(library)) = (self.editing.take(), self.library()) else {
            self.close_editor();
            return;
        };
        let original = library.items.get(form.index).cloned();
        let removing = library.clone().remove_item(form.index);
        self.close_editor();
        if let (Some(original), Some(removing)) = (original, removing) {
            self.apply(Change::Delete {
                index: form.index,
                original,
                removing,
            });
        }
    }

    /// One tab per open file, in order, then a `+` with New File and Load File. The tab named by
    /// `renaming` shows a text field editing its name.
    fn tab_strip(
        &self,
        ui: &mut Ui,
        p: &Palette,
        files_enabled: bool,
        mut renaming: Option<&mut (PathBuf, String)>,
    ) -> TabStrip {
        let mut clicked = None;
        let mut rename = None;
        let mut shown = None;
        let strip = egui::ScrollArea::horizontal()
            .id_salt("tabs")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    // Clear of the page's rounded corner.
                    ui.add_space(6.0);
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for file in &self.files {
                        let active = self.file().is_some_and(|open| open.is(&file.path));
                        let editing = renaming
                            .as_deref_mut()
                            .filter(|renaming| file.is(&renaming.0))
                            .map(|renaming| &mut renaming.1);
                        let tab = tab(ui, p, file, active, self.can_close(file), editing);
                        let (action, end) = tab.inner;
                        clicked = clicked.take().or(action);
                        rename = rename.take().or(end);
                        if active {
                            scroll_to_once(ui, &tab.response, &file.path);
                            shown = Some(tab.response.rect);
                        }
                    }
                    ui.add_space(6.0);
                    // The `+` popup holds only the two file entries; where `mobile` is on, the
                    // button opens the Files dialog.
                    if self.mobile {
                        if theme::add_button(ui, p, "Files").clicked() {
                            clicked = Some(TabAction::Menu(MenuAction::Files));
                        }
                    } else {
                        let button = theme::add_button(ui, p, "New File or Load File");
                        egui::Popup::menu(&button).show(|ui| {
                            let mut chosen = None;
                            file_entries(ui, files_enabled, &mut chosen);
                            if let Some(action) = chosen {
                                clicked = Some(TabAction::Menu(action));
                            }
                        });
                    }
                });
            });
        // A tab scrolled out of sight is not joined.
        let shown = shown.map(|rect| rect.intersect(strip.inner_rect));
        TabStrip {
            clicked,
            rename,
            shown: shown.filter(|rect| rect.is_positive()),
        }
    }

    /// The space around and inside the page: slim on a phone, whose width goes to the items'
    /// text; elsewhere halved in a low window, so the whole add row stays above a keyboard.
    fn page_margin(&self) -> f32 {
        if self.mobile {
            6.0
        } else if self.low {
            8.0
        } else {
            16.0
        }
    }

    /// The page of the shown file (its lines, the add row and the list), under the tab strip
    /// unless the window is `compact`.
    fn tabs_and_page(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        files_enabled: bool,
        compact: bool,
    ) -> Option<Clicked> {
        let strip = (!compact).then(|| {
            let mut renaming = self.renaming.take();
            let strip = self.tab_strip(ui, p, files_enabled, renaming.as_mut());
            // Applied before the click: a click elsewhere ends the edit in the frame it happens.
            self.finish_rename(renaming, strip.rename);
            // The tabs stand on the page's top border.
            ui.add_space(-ui.spacing().item_spacing.y - 1.0);
            (strip.clicked, strip.shown)
        });
        let (tab_clicked, shown_tab) = strip.unwrap_or((None, None));
        // An id of its own, so the add row's focus and the list's scroll position survive a
        // change between the two layouts.
        let page = egui::UiBuilder::new().scope_id(egui::Id::unique("page"));
        let row = ui
            .scope_builder(page, |ui| {
                Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(6.0)
                    .inner_margin(self.page_margin())
                    .show(ui, |ui| self.content(ui, p, files_enabled))
                    .inner
            })
            .inner;
        if let Some(shown) = shown_tab {
            // The shown tab opens into the page: its part of the border is covered.
            let gap = egui::Rect::from_min_max(
                egui::pos2(shown.left() + 1.0, shown.bottom() - 1.0),
                egui::pos2(shown.right() - 1.0, shown.bottom() + 1.0),
            );
            ui.painter().rect_filled(gap, 0.0, p.panel);
        }
        tab_clicked.map(Clicked::Tab).or(row)
    }

    /// The list of open files that stands in for the tab strip of a narrow window. Returns what
    /// the strip reports, a click and how a rename ended, and whether the list asked to close.
    fn chooser_dialog(
        &self,
        ctx: &egui::Context,
        p: &Palette,
        files_enabled: bool,
        mut renaming: Option<&mut (PathBuf, String)>,
    ) -> (Option<TabAction>, Option<RenameEnd>, bool) {
        let edit_open = renaming.is_some();
        let mut clicked = None;
        let mut rename = None;
        let mut done = false;
        let shown = theme::dialog(ctx, p, "open-files", 360.0, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(
                RichText::new("Open files")
                    .font(theme::bold(17.5))
                    .color(p.text),
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for file in &self.files {
                    let height = if theme::touch(ui) { theme::TOUCH } else { 32.0 };
                    let size = egui::vec2(ui.available_width(), height);
                    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                        // Always drawn: a touch screen has no pointer to show it under.
                        let close = ui.add_enabled_ui(self.can_close(file), |ui| {
                            theme::close_button(ui, p, &format!("Close {}", file.name), true)
                        });
                        if close.inner.clicked() {
                            clicked = Some(TabAction::Close(file.path.clone()));
                        }
                        let more = theme::more_button(ui, p, &format!("Tab menu of {}", file.name));
                        let menu = egui::Popup::menu(&more).show(|ui| {
                            if ui.button("Rename tab").clicked() {
                                clicked = Some(TabAction::Rename(file.path.clone()));
                                ui.close();
                            }
                            if ui.button("Archive Settings…").clicked() {
                                clicked = Some(TabAction::ArchiveSettings(file.path.clone()));
                                ui.close();
                            }
                        });
                        // As a sublayer the menu stays above the dialog.
                        if let Some(menu) = &menu {
                            ui.ctx().set_sublayer(ui.layer_id(), menu.response.layer_id);
                        }
                        let room = egui::vec2(ui.available_width(), height);
                        if let Some((_, text)) = renaming
                            .as_deref_mut()
                            .filter(|renaming| file.is(&renaming.0))
                        {
                            let (rect, _) = ui.allocate_exact_size(room, egui::Sense::hover());
                            let field_height = if theme::touch(ui) { height } else { 22.0 };
                            let field = egui::Rect::from_center_size(
                                rect.center(),
                                egui::vec2(rect.width(), field_height),
                            );
                            let font = egui::FontId::proportional(12.6);
                            let end = rename_field(ui, field, text, &file.path, font);
                            rename = rename.take().or(end);
                        } else {
                            let mut name = RichText::new(&file.name);
                            if file.error.is_some() {
                                name = name.color(p.due);
                            }
                            let name = egui::Button::new(name)
                                .selected(self.file().is_some_and(|open| open.is(&file.path)))
                                .truncate()
                                .min_size(room);
                            if ui.add(name).on_hover_text(tab_hover(file)).clicked() {
                                clicked = Some(TabAction::Switch(file.path.clone()));
                            }
                        }
                    });
                }
            });
            ui.horizontal(|ui| {
                if self.mobile {
                    if theme::secondary_button(ui, "Files…").clicked() {
                        clicked = Some(TabAction::Menu(MenuAction::Files));
                    }
                } else {
                    for (text, action) in [
                        ("New File…", MenuAction::NewFile),
                        ("Load File…", MenuAction::LoadFile),
                    ] {
                        let button = ui
                            .add_enabled_ui(files_enabled, |ui| theme::secondary_button(ui, text));
                        if button.inner.clicked() {
                            clicked = Some(TabAction::Menu(action));
                        }
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    done = theme::secondary_button(ui, "Done").clicked();
                });
            });
        });
        // Escape while a name is being edited only cancels the edit, which the modal cannot tell.
        let dismissed =
            done || shown.backdrop_response.clicked() || (shown.should_close() && !edit_open);
        (clicked, rename, dismissed)
    }

    /// The app and file lines, the add row and the list, or New File and Load File when no file is
    /// open. Returns what was clicked there.
    fn content(&mut self, ui: &mut Ui, p: &Palette, files_enabled: bool) -> Option<Clicked> {
        let missing = self.not_on_phone();
        let file_error = missing.as_ref().or_else(|| self.file()?.error.as_ref());
        let errors = [self.config_error.as_ref(), self.error.as_ref(), file_error];
        for error in errors.into_iter().flatten() {
            ui.label(RichText::new(error).color(p.due));
            ui.add_space(8.0);
        }
        let notice = self.broken_links_notice();
        let blocked = notice.is_some();
        let mut fix = None;
        if let Some((lines, button, clicked)) = notice {
            for line in &lines {
                ui.label(RichText::new(line).color(p.due));
                ui.add_space(8.0);
            }
            if theme::primary_button(ui, button).clicked() {
                fix = Some(clicked);
            }
            ui.add_space(8.0);
        }
        // The way out of a conflict, under the line of the file it closed.
        if let Some(file) = self.file()
            && file.conflict.is_some()
        {
            // One discard at a time: `discarding` names only one.
            let button = ui.add_enabled_ui(self.discarding.is_none(), |ui| {
                theme::primary_button(ui, "Discard local changes…")
            });
            if button.inner.clicked() {
                fix = Some(Clicked::Discard(file.path.clone()));
            }
            ui.add_space(8.0);
        }
        self.sub_item_parent();
        let moved = self.moved_item();
        let drag = self.move_mode.as_ref().is_some_and(|mode| mode.drag);
        self.add_row(ui, p, blocked);
        let row = Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(6.0)
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                let Some(file) = self.file() else {
                    return start_page(ui, p, files_enabled, self.mobile).map(Clicked::Menu);
                };
                // A tab whose file failed to load: its file line says why.
                let Some(library) = file.library.as_ref() else {
                    let text = if self.mobile {
                        "No file loaded. Open Files in the menu at the left of the title bar to \
                         create or open a file."
                    } else {
                        "No file loaded. Use New File or Load File in the menu at the left of the \
                         title bar to create or select a todo.txt file."
                    };
                    empty_state(ui, p, text);
                    return None;
                };
                let today = chrono::Local::now().date_naive();
                let rows = list::rows(library, &self.config, today, &file.projects, &file.contexts);
                let rows = list::fold(&library.items, &rows, &file.collapsed);
                if rows.is_empty() {
                    // Also when every item is filtered out.
                    empty_state(ui, p, "No items found.");
                    None
                } else {
                    let (projects, contexts) = (&file.projects, &file.contexts);
                    // Asked once per frame; no row has a menu while a parent is picked.
                    let parents = moved.map(|index| library.possible_parents(index));
                    let pick = (moved.zip(parents.as_deref())).map(|(moved, parents)| list::Pick {
                        moved,
                        parents,
                        drag,
                    });
                    let targets = (!blocked && pick.is_none()).then(|| self.move_targets());
                    let targets = targets.as_deref();
                    let shown = list::show(
                        ui,
                        p,
                        &library.items,
                        &rows,
                        projects,
                        contexts,
                        targets,
                        pick.as_ref(),
                    );
                    shown.map(Clicked::Row)
                }
            })
            .inner;
        fix.or(row)
    }

    /// The error lines on the broken links of the shown file, and the button that fixes them.
    fn broken_links_notice(&self) -> Option<(Vec<String>, &'static str, Clicked)> {
        let library = self.library()?;
        let names = |group: &[usize]| {
            let names: Vec<_> = group
                .iter()
                .map(|&i| library.items[i].description.as_str())
                .collect();
            names.join("; ")
        };
        Some(match broken_links(library)? {
            BrokenLinks::RepeatedUuids(groups) => {
                let line = |group: &Vec<usize>| {
                    format!(
                        "These items share a uuid, so their sub-items cannot be told apart: {}. \
                         Nothing in this file can be changed until that is fixed: Fix uuids keeps \
                         the uuid and the sub-items on the first of them and removes it from the \
                         others.",
                        names(group)
                    )
                };
                let lines = groups.iter().map(line).collect();
                (lines, "Fix uuids", Clicked::FixUuids)
            }
            BrokenLinks::Cycles(groups) => {
                let line = |group: &Vec<usize>| {
                    format!(
                        "A sub: link cycle runs through: {}. Nothing in this file can be changed \
                         until that is fixed: Fix cycles removes the sub: tag from every item on \
                         a cycle.",
                        names(group)
                    )
                };
                let lines = groups.iter().map(line).collect();
                (lines, "Fix cycles", Clicked::FixCycles)
            }
            BrokenLinks::MissingParents(items) => {
                let line = format!(
                    "sub: names a parent that is not in this file, on: {}. Nothing in this file \
                     can be changed until that is fixed: Fix parents removes the sub: tag from \
                     every such item.",
                    names(&items)
                );
                (vec![line], "Fix parents", Clicked::FixParents)
            }
        })
    }
}

impl RepoSync {
    /// Queues a sync of the repository for those of `files` that sync through it.
    fn sync(&mut self, files: &[OpenFile], now: Instant) {
        let paths = files
            .iter()
            .filter(|file| file.repo.as_ref() == Some(&self.key))
            .filter_map(OpenFile::loaded_path)
            .collect();
        self.worker.sync(paths);
        self.last_sync = now;
    }
}

fn find_file<'a>(files: &'a mut [OpenFile], path: Option<&Path>) -> Option<&'a mut OpenFile> {
    let path = path?;
    files.iter_mut().find(|file| file.is(path))
}

fn find_repo<'a>(repos: &'a mut [RepoSync], key: Option<&RepoKey>) -> Option<&'a mut RepoSync> {
    let key = key?;
    repos.iter_mut().find(|repo| &repo.key == key)
}

/// The sync of repository `key`, started with a worker when no open file uses it yet.
fn ensure_repo<'a>(
    repos: &'a mut Vec<RepoSync>,
    key: &RepoKey,
    handles: &Handles,
) -> Option<&'a mut RepoSync> {
    if !repos.iter().any(|known| &known.key == key) {
        repos.push(RepoSync {
            key: key.clone(),
            worker: Worker::start(key.vcs, handles.clone()),
            status: None,
            last_sync: Instant::now(),
            waiting: false,
        });
    }
    find_repo(repos, Some(key))
}

/// What keeps a todo file from taking changes, with the indices of the items in each group.
enum BrokenLinks {
    RepeatedUuids(Vec<Vec<usize>>),
    Cycles(Vec<Vec<usize>>),
    MissingParents(Vec<usize>),
}

/// The problem that blocks `library`: repeated uuids come before link cycles, and those before
/// missing parents, one at a time.
fn broken_links(library: &TodoLibrary) -> Option<BrokenLinks> {
    let repeated = library.repeated_uuids();
    if !repeated.is_empty() {
        return Some(BrokenLinks::RepeatedUuids(repeated));
    }
    let cycles = library.link_cycles();
    if !cycles.is_empty() {
        return Some(BrokenLinks::Cycles(cycles));
    }
    let missing = library.missing_parents();
    (!missing.is_empty()).then_some(BrokenLinks::MissingParents(missing))
}

impl OpenFile {
    /// The file of the session at `path`, not loaded yet; `name` is its entry's tab label.
    fn new(path: PathBuf, name: Option<String>) -> Self {
        let name = name.unwrap_or_else(|| file_name_of(&path));
        OpenFile {
            path,
            name,
            ..OpenFile::default()
        }
    }

    /// A file loaded at its canonical path, labelled `name` or by its file name.
    fn loaded(library: TodoLibrary, name: Option<String>) -> Self {
        let mut file = OpenFile::new(PathBuf::from(&library.file_name), name);
        file.library = Some(library);
        file.seen = disk_state(&file.path);
        file
    }

    /// Runs the check on open again on `repo`, the file's repository, after another program
    /// changed a synced file: its result reloads the file, and asks first when the
    /// change was not committed (`App::checked`), as on open. Not while the outside-changes
    /// question is already open. True when the check was queued; the pending changes wait for it.
    fn recheck(&mut self, repo: Option<&mut RepoSync>) -> bool {
        let (Some(repo), Some(key), None, Some(path)) =
            (repo, &self.repo, &self.asking, self.loaded_path())
        else {
            return false;
        };
        repo.worker.check(key.root.clone(), path);
        self.checking = true;
        true
    }

    /// Whether another program changed the loaded file since the app last read or wrote it. A
    /// file that is gone or unreadable counts as unchanged: the next load or write reports it.
    fn changed_on_disk(&self) -> bool {
        self.library.is_some() && disk_state(&self.path).is_some_and(|now| Some(now) != self.seen)
    }

    /// The file's path, while it is loaded: only a loaded file is placed, checked or synced.
    fn loaded_path(&self) -> Option<PathBuf> {
        self.library.as_ref().map(|_| self.path.clone())
    }

    /// Whether this is the open file at `path`, loaded or not.
    fn is(&self, path: &Path) -> bool {
        self.path == path
    }

    /// Whether this is the open file at `canonical`, also when its entry names it another way
    /// (a file missing at startup is not resolved yet).
    fn resolves_to(&self, canonical: &Path) -> bool {
        self.is(canonical)
            || (self.library.is_none() && resolve(&self.path).is_ok_and(|path| path == canonical))
    }

    /// Finds where the file syncs and, in a repository, assigns it there and queues its check on
    /// open on the repository's worker, so syncs list it from now on. The file has left any
    /// repository it was in.
    fn connect(&mut self, repos: &mut Vec<RepoSync>, config: &AppConfig, handles: &Handles) {
        self.repo = None;
        self.not_syncing = None;
        self.choose_vcs = None;
        self.asking = None;
        self.checking = false;
        let Some(path) = self.loaded_path() else {
            return;
        };
        match sync::place(&path, config) {
            Place::NoSync => {}
            Place::Ambiguous(found) => self.choose_vcs = Some(found),
            Place::Repo(key) => {
                if let Some(repo) = ensure_repo(repos, &key, handles) {
                    repo.worker.check(key.root.clone(), path);
                    self.repo = Some(key);
                    self.checking = true;
                }
            }
        }
    }

    /// Closes the file: its repository has conflicts, which a reload would read as items. Pending
    /// changes cannot be written into it. It stays among the open files, with the reason.
    fn close_conflicted(&mut self, mobile: bool) {
        self.conflict = self.repo.take();
        self.checking = false;
        // A file waiting for the outside-changes answer is in the repository's syncs too.
        self.asking = None;
        let file = self.library.take().map(|library| library.file_name);
        let lost = match std::mem::take(&mut self.pending).len() {
            0 => String::new(),
            1 => " One change made during the sync was not saved.".to_owned(),
            n => format!(" {n} changes made during the sync were not saved."),
        };
        let file = match &self.conflict {
            // A phone cannot browse to its clones, so the path says nothing there.
            Some(key) if mobile => {
                format!("{}:{}", file_name_of(&key.root), file_name_of(&self.path))
            }
            _ => file.unwrap_or_default(),
        };
        self.error = Some(if mobile {
            format!(
                "The changes to {file} on this device conflict with the ones in its repository. \
                 Discard the local changes to sync it again.{lost}"
            )
        } else {
            format!(
                "The repository holding {file} has conflicts or a stopped rebase or merge; resolve \
                 them by hand, then load the file again.{lost}"
            )
        });
    }

    /// Closes the file after the user declined to commit its outside changes.
    fn close_modified(&mut self) {
        self.repo = None;
        let file = self.library.take().map(|library| library.file_name);
        self.error = Some(format!(
            "{} has changes rtm did not commit; commit or revert them by hand, then load the file \
             again.",
            file.unwrap_or_default()
        ));
    }

    /// Why the file takes no change but the fix, if anything does.
    fn broken_links(&self) -> Option<BrokenLinks> {
        self.library.as_ref().and_then(broken_links)
    }

    /// Queues an archive of the item trees done before `cutoff`, written with the next flush.
    fn queue_archive(&mut self, cutoff: NaiveDate) {
        if self.broken_links().is_some() {
            return;
        }
        self.pending.push(Change::Archive {
            cutoff,
            archived: Vec::new(),
        });
    }

    /// Whether an item moved out of this file waits for its target to be written (`delivered`).
    fn waits_for_move(&self, delivered: &[u64]) -> bool {
        self.pending
            .iter()
            .filter_map(Change::move_out)
            .any(|id| !delivered.contains(&id))
    }

    /// Writes the pending changes and queues their commit on `repo`, the file's repository,
    /// unless it has a job outstanding: it may be a pull about to change the file, and the changes
    /// are redone on what it brings. With a commit to follow, one change is written and committed
    /// per call, so every commit holds one change; the next follows once the commit is done. An
    /// archive not written yet comes last. An item moved out of the file is removed from it on disk
    /// only after its target was written: the move's id is in `delivered`, to which this file's
    /// arriving moves are added once written. False when the write failed; the changes then stay
    /// pending.
    fn flush(
        &mut self,
        mut repo: Option<&mut RepoSync>,
        delivered: &mut Vec<u64>,
        mut form: Option<&mut EditForm>,
        unlocked: bool,
        locks: &LockDir,
    ) -> bool {
        // Set again below if the lock is still held; a file skipped here is not waiting for it.
        let retry = self.locked_out.take();
        // During the check on open a write would look like an outside change.
        if self.pending.is_empty()
            || self.checking
            || repo.as_ref().is_some_and(|repo| repo.worker.busy())
            || self.waits_for_move(delivered)
        {
            return true;
        }
        // The lock first, then the check for outside changes: another rtm process could otherwise
        // save in between. The UI thread never waits for it (a pull may hold it for a minute); the
        // changes stay pending and are tried again. `unlocked` writes without it (on exit).
        let lock = match self.loaded_path() {
            Some(_) if unlocked => None,
            // Each attempt takes about 10 ms of the UI thread, so not on every frame.
            Some(_) if retry.is_some_and(|at| Instant::now() < at) => {
                self.locked_out = retry;
                return true;
            }
            Some(path) => match try_lock_briefly(locks, &rtmsync::lock_target(&path)) {
                Ok(Some(lock)) => Some(lock),
                Ok(None) => {
                    self.locked_out = Some(Instant::now() + LOCK_RETRY);
                    return true;
                }
                Err(e) => {
                    self.error = Some(format!("Cannot lock {}: {e}", path.display()));
                    return false;
                }
            },
            None => return true,
        };
        // Another program changed the file: the changes are redone on what it wrote, as after a
        // pull, instead of writing over it. A synced file is checked as on open first, so an
        // edit nobody committed is asked about before the app's commit would take it.
        if self.changed_on_disk() {
            if self.recheck(repo.as_deref_mut()) {
                return true;
            }
            self.reload(form.as_deref_mut());
            // A failed read, or a file written again during it: no save over what was not read.
            if self.pending.is_empty() || self.changed_on_disk() {
                return true;
            }
        }
        let Some(library) = &mut self.library else {
            return true;
        };
        // While the outside-changes question is open, a commit would take those changes (or add
        // the untracked file) before the user answers; the write alone keeps the edit.
        let commit = repo.is_some() && self.asking.is_none();
        let mut changes = std::mem::take(&mut self.pending);
        // Nothing is committed while the todo file's question is open, so the archive waits for
        // the answer; written now, it would look like an outside change to the archive later.
        // It also waits while the edit dialog is open on an item here: the dialog keeps its item
        // by position, which the archive would shift. And while `complete_question` is open, as no
        // archive is written under an open question about the file's items.
        if self.asking.is_some() || self.edited.is_some() || self.completion.is_some() {
            let (archives, rest) = changes
                .into_iter()
                .partition(|change| change.due_archive().is_some());
            self.pending = archives;
            changes = rest;
        }
        // One change per commit: the first that is not an archive still to be written; the others
        // stay pending, and the archive comes when nothing else is.
        let mut single = false;
        if commit
            && let Some(at) = changes
                .iter()
                .position(|change| change.due_archive().is_none())
        {
            let change = changes.remove(at);
            self.pending.append(&mut changes);
            changes.push(change);
            single = true;
        }
        // The archive is written here, under the lock and with the worker idle, since
        // `TodoLibrary::archive` appends to it at once; the later cutoff covers an earlier one.
        // One written before a failed save stays as it is, to be committed with the archive file.
        let cutoff = changes.iter().filter_map(Change::due_archive).max();
        changes.retain(|change| change.due_archive().is_none());
        if let Some(cutoff) = cutoff {
            match library.archive(Some(cutoff)) {
                Ok(archived) if archived.is_empty() => {}
                Ok(archived) => changes.push(Change::Archive { cutoff, archived }),
                Err(e) => {
                    self.error = Some(format!("{}: {e}", library.archive_path().display()));
                }
            }
        }
        if changes.is_empty() {
            return true;
        }
        // The list in memory shows every pending change, so with others pending the change is
        // written on the file as it is on disk, and the list stays as it is.
        let others = single
            && self
                .pending
                .iter()
                .any(|change| change.due_archive().is_none());
        let written = match changes.as_slice() {
            [change] if others => {
                let mut disk = TodoLibrary::new(library.file_name.clone());
                disk.load().and_then(|()| {
                    if change.redo(&mut disk) {
                        disk.save().map(|()| true)
                    } else {
                        Ok(false)
                    }
                })
            }
            _ => library.save().map(|()| true),
        };
        match written {
            Ok(true) => {}
            // The file no longer holds the change's item: read again, which redoes what still
            // applies and names what it dropped.
            Ok(false) => {
                changes.append(&mut self.pending);
                self.pending = changes;
                self.reload(form);
                return true;
            }
            Err(e) => {
                self.error = Some(format!("{}: {e}", library.file_name));
                // Tried again with the next flush, ahead of anything held back or added since.
                changes.append(&mut self.pending);
                self.pending = changes;
                return false;
            }
        }
        self.seen = disk_state(&self.path);
        delivered.extend(changes.iter().filter_map(|change| match change {
            Change::MoveIn { id, .. } => Some(*id),
            _ => None,
        }));
        // The lock goes with the commit and is released once it is done; with no commit queued it
        // is released here.
        if let Some(repo) = repo.filter(|_| commit)
            && let [change] = changes.as_slice()
        {
            let mut files = vec![PathBuf::from(&library.file_name)];
            if matches!(change, Change::Archive { .. }) {
                files.push(library.archive_path());
            }
            if let Some(described) = change.describe() {
                repo.worker.commit(files, described, lock, unlocked);
            }
        }
        true
    }

    /// Reads the file again after a pull changed it, redoes the pending changes on it, and, when
    /// the edit dialog is open on one of its items, finds that item in the result for `form`.
    fn reload(&mut self, form: Option<&mut EditForm>) {
        let Some(library) = &mut self.library else {
            return;
        };
        // Taken before the read: a write by another program during it is then still noticed.
        let state = disk_state(&self.path);
        if let Err(e) = library.load() {
            self.error = Some(format!("{}: {e}", library.file_name));
            return;
        }
        self.seen = state;
        let mut dropped = Vec::new();
        // shortcut: pending changes are redone even on a file the read found with broken links;
        // drop them with a note if that is ever seen.
        self.pending.retain(|change| {
            let redone = change.redo(library);
            if !redone {
                dropped.extend(change.describe().map(|change| change.to_string()));
            }
            redone
        });
        let mut notes = Vec::new();
        if !dropped.is_empty() {
            notes.push(format!(
                "A sync changed or removed the item of a change made meanwhile, which was not \
                 applied: {}",
                dropped.join("; ")
            ));
        }
        if let Some(change) = &self.completion
            && (broken_links(library).is_some() || !change.redo(&mut library.clone()))
        {
            self.completion = None;
            notes.push(
                "A sync changed this item or its sub-items; nothing was completed.".to_owned(),
            );
        }
        if !notes.is_empty() {
            self.error = Some(notes.join("\n"));
        }
        // `edited` is set only while the dialog is open on this file's item.
        let (Some(form), Some(original)) = (form, &self.edited) else {
            return;
        };
        let Some(index) = find_item(&library.items, form.index, original) else {
            self.stale = true;
            return;
        };
        form.index = index;
        if (form.confirm_delete.is_some() || form.confirm_move.is_some())
            && let Some(removing) = &self.deleting
            && library.clone().remove_item(index).as_ref() != Some(removing)
        {
            self.stale = true;
        }
    }
}

/// egui asks for a keyboard only while the focused field is in view, and a phone's keyboard takes
/// that view: without this it closes, gives the room back and opens again, without end.
fn keep_keyboard(ctx: &egui::Context) {
    type Asked = (Option<egui::Id>, egui::output::IMEOutput, bool);
    let key = egui::Id::unique("keyboard");
    let focused = ctx.memory(|m| m.focused());
    if let Some(ime) = ctx.output(|o| o.ime) {
        ctx.data_mut(|d| d.insert_temp(key, (focused, ime, false)));
        return;
    }
    let Some((field, ime, kept)) = ctx.data(|d| d.get_temp::<Asked>(key)) else {
        return;
    };
    if focused.is_some() && focused == field {
        let ime = egui::output::IMEOutput {
            should_interrupt_composition: false,
            ..ime
        };
        ctx.output_mut(|o| o.ime = Some(ime));
        // egui drops the focus of a field that is gone only after its frame: look once more.
        if !kept {
            ctx.data_mut(|d| d.insert_temp(key, (field, ime, true)));
            ctx.request_repaint();
        }
    }
}

impl eframe::App for App {
    /// Writes and commits the pending changes and syncs once more, within a few seconds.
    fn on_exit(&mut self) {
        let now = Instant::now();
        let limit = now + EXIT_SYNC_TIMEOUT;
        let exit = self.exit.get_or_insert_with(|| Exit::new(now));
        exit.sync_until = Some(exit.sync_until.map_or(limit, |until| until.min(limit)));
        // The first pass also tries a write that failed earlier once more.
        loop {
            self.sync_results();
            if self.exit_step(Instant::now()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Runs before each `ui`, and also while the window is hidden (when a repaint was requested).
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.exit_frame(ctx, Instant::now()) {
            return;
        }
        self.watch_files(ctx, Instant::now());
        self.sync_results();
        self.background_results();
        self.access_results();
        self.leave_step(Instant::now());
        self.reconnect_when_idle();
        self.show_question();
        self.dialog_result();
        self.tick(Instant::now());
        self.archive_due(Instant::now());
        self.updates.results();
        self.updates
            .tick(Instant::now(), self.config.beta(), &self.handles.ctx);
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.draw(ui, frame);
        keep_keyboard(ui.ctx());
        #[cfg(target_os = "android")]
        crate::android::frame_done(ui.ctx());
    }

    /// Adds a waiting paste to the frame's events, and hands the platform's insets to egui as the
    /// safe area, in points. Before the first report the safe area is left alone; after it every
    /// frame carries them, zeros included, because egui keeps the last safe area it was given.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(text) = self.pasted.take() {
            raw_input.events.push(egui::Event::Paste(text));
        }
        let Some([left, top, right, bottom]) = self.insets.get() else {
            return;
        };
        // The window's own scale: `ctx.pixels_per_point()` is the last frame's, which is 1 in the
        // first one.
        let scale = raw_input.viewport().native_pixels_per_point.map_or_else(
            || ctx.pixels_per_point(),
            |native| native * ctx.zoom_factor(),
        );
        let points = |pixels: i32| pixels as f32 / scale;
        raw_input.safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
            left: points(left),
            right: points(right),
            top: points(top),
            bottom: points(bottom),
        }));
    }
}

impl App {
    /// The page, inside the part of the window the system bars and the keyboard leave. The strips
    /// around it take the colors of the bars they continue, and the page's color elsewhere.
    fn draw(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Set before anything is drawn; the root `ui` has copied the style already.
        let size = if self.mobile {
            egui::Vec2::splat(theme::TOUCH)
        } else {
            egui::Spacing::default().interact_size
        };
        if ui.spacing().interact_size != size {
            ctx.all_styles_mut(|style| style.spacing.interact_size = size);
            ui.spacing_mut().interact_size = size;
        }
        let content = ctx.content_rect();
        if content == ctx.viewport_rect() {
            self.show(ui, frame);
            return;
        }
        let p = theme::palette(ui);
        let window = ctx.viewport_rect();
        let painter = ui.painter().clone();
        painter.rect_filled(window, 0.0, p.bg);
        // Reserved under the page, and filled once it is known where the bars are.
        let header = painter.add(egui::Shape::Noop);
        let line = painter.add(egui::Shape::Noop);
        let sidebar = painter.add(egui::Shape::Noop);
        let bars = ui
            .scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                self.show(ui, frame)
            })
            .inner;
        let top = window.with_max_y(bars.header_bottom);
        painter.set(header, egui::Shape::rect_filled(top, 0.0, p.header));
        // The title bar's own line stops at the content's sides.
        let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
        let y = bars.header_bottom - 0.5;
        // Cut where the page covers the content's part.
        let line_shape = egui::Shape::hline(window.x_range(), y, stroke);
        painter.with_clip_rect(top).set(line, line_shape);
        if let Some(sidebar_top) = bars.sidebar_top {
            let strip = egui::Rect::from_min_max(
                egui::pos2(window.left(), sidebar_top),
                egui::pos2(content.left(), window.bottom()),
            );
            painter.set(sidebar, egui::Shape::rect_filled(strip, 0.0, p.panel));
        }
        // A modal's backdrop covers the content only.
        if self.modal_open() || self.sidebar_open || self.exit_held() {
            let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("strip shade"));
            let mut shade = ctx.layer_painter(layer);
            // A layer painter is clipped to the content.
            shade.set_clip_rect(window);
            let sides = window
                .with_min_y(content.top())
                .with_max_y(content.bottom());
            for strip in [
                window.with_max_y(content.top()),
                window.with_min_y(content.bottom()),
                sides.with_max_x(content.left()),
                sides.with_min_x(content.right()),
            ] {
                shade.rect_filled(strip, 0.0, theme::BACKDROP);
            }
        }
    }

    /// The header, the sidebar and the page, in the area `ui` covers.
    fn show(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) -> Bars {
        let p = theme::palette(ui);
        // Compared in every frame: a window is often resized right after it opens.
        let size = ui.ctx().content_rect().size();
        let narrow = size.x < NARROW_WIDTH;
        // A tab rename and the chooser open and close a phone's keyboard, which must not take them.
        if self.renaming.is_none() && !self.chooser {
            self.low = size.y < LOW_HEIGHT;
        }
        // No tab strip: the title names the shown file and the chooser lists the files.
        let compact = narrow || self.low;
        // The chooser stays out of a frame that began with the close question, so the input that
        // answers it never reaches the chooser.
        let closing = self.confirm_close.is_some();
        // While the exit waits, nothing under the overlay takes input.
        let held = self.exit_held();
        if held {
            ui.disable();
        }
        // Escape leaves the pick mode unless it belongs to something else: the title bar's menu,
        // the sidebar over the list and a tab's rename field read the key later in the frame
        // without consuming it. A drag ends with egui's own, which Escape ends too.
        let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if escaped
            && !held
            && !self.modal_open()
            && !self.sidebar_open
            && self.renaming.is_none()
            && !egui::Popup::is_any_open(ui.ctx())
        {
            self.move_mode = None;
        }
        // The status of the shown file's repository, or why the file does not sync.
        let status = self.file().and_then(|file| match self.repo_of(file) {
            _ if file.checking => Some(SyncStatus::Busy("Checking…")),
            Some(repo) if repo.waiting => Some(SyncStatus::Busy("Unlocking…")),
            Some(repo) if repo.worker.syncing() => Some(SyncStatus::Busy("Syncing…")),
            Some(repo) => repo.status.clone().map(SyncStatus::Text),
            None => file.not_syncing.clone().map(SyncStatus::Text),
        });
        // A phone has no hover, so a failure is not cut within the title bar but read below it.
        let (status, failure) = match status {
            Some(SyncStatus::Text(line)) if self.mobile => (None, Some(line)),
            status => (status, None),
        };
        // Sync now: shown when a repository has a remote, enabled unless all of those sync.
        let remotes: Vec<_> = self
            .repos
            .iter()
            .map(|r| &r.worker)
            .filter(|worker| worker.has_remote())
            .collect();
        let sync_button =
            (!remotes.is_empty()).then(|| !remotes.iter().all(|worker| worker.syncing()));
        // New File and Load File: disabled while a file dialog is open.
        let files_enabled = self.dialog.is_none();
        let archive_enabled = self
            .file()
            .is_some_and(|file| file.library.is_some() && file.broken_links().is_none());
        self.prune_selection();
        let header = egui::Panel::top("header")
            .frame(Frame::NONE)
            .show(ui, |ui| {
                let enabled = (files_enabled, archive_enabled);
                let sidebar = if narrow {
                    self.sidebar_open
                } else {
                    !self.config.sidebar_hidden
                };
                header(
                    ui,
                    p,
                    (status.as_ref(), sync_button),
                    compact.then(|| (self.files.len(), self.file())),
                    enabled,
                    sidebar,
                    self.mobile,
                )
            });
        let header_bottom = header.response.rect.bottom();
        let clicked = header.inner;
        let ctx = ui.ctx().clone();
        match clicked.or_else(|| self.shortcut(&ctx).map(HeaderAction::Menu)) {
            Some(HeaderAction::Sync) => self.sync_now(Instant::now()),
            // A narrow window never touches the saved state.
            Some(HeaderAction::Sidebar) if narrow => self.sidebar_open = !self.sidebar_open,
            Some(HeaderAction::Sidebar) => {
                self.config.sidebar_hidden = !self.config.sidebar_hidden;
                self.save_config();
            }
            Some(HeaderAction::Menu(action)) => self.menu_action(action, &ctx, frame),
            Some(HeaderAction::Chooser) => self.chooser = true,
            None => {}
        }
        // Hidden, not left out, so the ids of the widgets after it stay.
        egui::Panel::top("sync failure")
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(p.header)
                    .inner_margin(Margin::symmetric(20, 8)),
            )
            .show_collapsible(ui, &mut failure.is_some(), |ui| {
                ui.set_width(ui.available_width());
                let line = failure.as_deref().unwrap_or_default();
                ui.label(RichText::new(line).size(12.6).color(Color32::WHITE));
            });
        if let Some(notice) = self.updates.shown().cloned() {
            let clicked = egui::Panel::top("update notice")
                .frame(Frame::NONE)
                .show(ui, |ui| update_notice(ui, p, &notice))
                .inner;
            match clicked {
                Some(NoticeAction::Download) => ctx.open_url(egui::OpenUrl::new_tab(&notice.url)),
                Some(NoticeAction::Close) => self.updates.dismissed = true,
                None => {}
            }
        }
        // Never stacked with a dialog or the exit overlay. Not part of `modal_open`: a question
        // that is waiting must not wait for the sidebar.
        if !narrow || held || self.modal_open() {
            self.sidebar_open = false;
        }
        // The tab strip stands in for the chooser; without the strip a name field shows in the
        // chooser only.
        if !compact {
            self.chooser = false;
        } else if !self.chooser {
            self.renaming = None;
        }
        // Hidden, not left out, in a narrow window, so the ids of the widgets after it stay.
        let mut sidebar_shown = !narrow && !self.config.sidebar_hidden;
        // What the top panels leave, for the sidebar that opens over the list.
        let below = ui.available_rect_before_wrap();
        egui::Panel::left("sidebar")
            .exact_size(220.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.panel).inner_margin(16.0))
            .show_collapsible(ui, &mut sidebar_shown, |ui| {
                self.sidebar(ui, p);
                // Right border, drawn on the outer edge of the panel's margin.
                let edge = ui.max_rect().expand(16.0);
                ui.painter().vline(
                    edge.right() - 0.5,
                    edge.y_range(),
                    Stroke::new(1.0, p.border),
                );
            });
        let bars = Bars {
            header_bottom,
            sidebar_top: sidebar_shown.then_some(below.top()),
        };
        if self.sidebar_open {
            self.sidebar_over_list(ui.ctx(), p, below);
        }
        let clicked = egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg).inner_margin(self.page_margin()))
            .show(ui, |ui| self.tabs_and_page(ui, p, files_enabled, compact))
            .inner;
        match clicked {
            Some(Clicked::Tab(action)) => self.tab_action(action, &ctx, frame),
            Some(Clicked::Menu(action)) => self.menu_action(action, &ctx, frame),
            Some(Clicked::Row(RowAction::Toggle(index))) => self.toggle(index),
            Some(Clicked::Row(RowAction::Collapse(index))) => self.toggle_collapsed(index),
            Some(Clicked::Row(RowAction::Edit(index))) => self.open_editor(index),
            Some(Clicked::Row(RowAction::AddSubItem(index))) => self.start_sub_items(index),
            Some(Clicked::Row(RowAction::MakeSubItem(index))) => self.start_move(index, false),
            Some(Clicked::Row(RowAction::Drag(index))) => self.start_move(index, true),
            Some(Clicked::Row(RowAction::Picked(index))) => self.pick_parent(index),
            Some(Clicked::Row(RowAction::MakeTopLevel(index))) => self.make_top_level(index),
            // The dialog asks, and its own buttons delete or move.
            Some(Clicked::Row(RowAction::Delete(index))) => {
                self.open_editor(index);
                self.ask_delete();
            }
            Some(Clicked::Row(RowAction::Move(index, target))) => {
                self.open_editor(index);
                self.ask_move(target);
            }
            Some(Clicked::Row(RowAction::Project(tag))) => {
                if let Some(file) = self.file_mut() {
                    toggle_tag(&mut file.projects, &tag, |t| &t.name);
                }
            }
            Some(Clicked::Row(RowAction::Context(tag))) => {
                if let Some(file) = self.file_mut() {
                    toggle_tag(&mut file.contexts, &tag, |t| &t.name);
                }
            }
            Some(Clicked::FixUuids) => self.apply(Change::RemoveRepeatedUuids),
            Some(Clicked::FixCycles) => self.apply(Change::RemoveLinkCycles),
            Some(Clicked::FixParents) => self.apply(Change::RemoveMissingParents),
            Some(Clicked::Discard(path)) => self.confirm_discard = Some(path),
            None => {}
        }
        // The one place a drag ends without a drop: the release anywhere, Escape and whatever else
        // ends egui's drag. After the row action, so the frame of the release still has its `Pick`.
        if self.move_mode.as_ref().is_some_and(|mode| mode.drag) && ctx.dragged_id().is_none() {
            self.move_mode = None;
        }
        if held {
            exit_overlay(ui.ctx());
            return bars;
        }
        self.vcs_question(&ui.ctx().clone(), p);
        self.sync_question(&ui.ctx().clone(), p);
        self.archive_question(&ui.ctx().clone(), p);
        self.close_question(&ui.ctx().clone(), p);
        self.discard_question(&ui.ctx().clone(), p);
        self.complete_question(&ui.ctx().clone(), p);
        if let Some(form) = &mut self.editing {
            match edit::show(ui.ctx(), p, form, self.mobile) {
                Some(Outcome::Save) => self.save_edit(),
                Some(Outcome::Cancel) => self.cancel_edit(),
                Some(Outcome::AskDelete) => self.ask_delete(),
                Some(Outcome::Delete) => self.delete_item(),
                Some(Outcome::AskMove(target)) => self.ask_move(target),
                Some(Outcome::Move) => {
                    let target = form.confirm_move.as_ref().map(|q| q.target.path.clone());
                    if let Some(target) = target {
                        self.move_item(&target);
                    }
                }
                None => {}
            }
        }
        if let Some(form) = &mut self.settings {
            match settings::show(ui.ctx(), p, form) {
                Some(settings::Outcome::Save) => self.save_settings(),
                Some(settings::Outcome::Cancel) => self.settings = None,
                None => {}
            }
        }
        self.apply_theme(ui.ctx());
        if self.about && about::show(ui.ctx(), p) {
            self.about = false;
        }
        let ignored_by =
            (self.archive_settings.as_ref()).and_then(|form| self.archive_ignored_by(&form.path));
        if let Some(form) = &mut self.archive_settings {
            match archive::show(ui.ctx(), p, form, ignored_by) {
                Some(settings::Outcome::Save) => self.save_archive_settings(),
                Some(settings::Outcome::Cancel) => self.archive_settings = None,
                None => {}
            }
        }
        let closable: Vec<PathBuf> = (self.files.iter())
            .filter(|file| self.file_list.is_some() && self.can_close(file))
            .map(|file| file.path.clone())
            .collect();
        let removable: Vec<String> = (self.file_list.iter().flat_map(|form| &form.sections))
            .filter(|section| self.can_remove_repository(&section.name))
            .map(|section| section.name.clone())
            .collect();
        let (key, host) = (self.shown_key(), self.asked_host());
        let shown = self
            .file_list
            .as_ref()
            .and_then(|list| list.access.as_ref());
        let token_saved =
            (self.access.as_ref().zip(shown)).is_some_and(|(access, name)| access.has_token(name));
        let setup = files::Setup {
            form: self.setup.as_mut(),
            default: self.identity.as_ref().map(Option::as_ref),
            own_identity: self.own_identity,
            signs_in: self.access.is_some(),
            token_saved,
            key,
            host,
        };
        if let Some(form) = &mut self.file_list
            && let Some(outcome) = files::show(ui.ctx(), p, form, &closable, &removable, setup)
        {
            self.files_outcome(outcome);
        }
        // Last, so a dialog it opens is first drawn once it is closed.
        if self.chooser && !closing {
            let mut renaming = self.renaming.take();
            let (action, end, dismissed) =
                self.chooser_dialog(&ctx, p, files_enabled, renaming.as_mut());
            self.finish_rename(renaming, end);
            if dismissed
                || !matches!(
                    action,
                    None | Some(TabAction::Close(_) | TabAction::Rename(_))
                )
            {
                self.chooser = false;
            }
            if let Some(action) = action {
                self.tab_action(action, &ctx, frame);
            }
        }
        bars
    }
}

/// Where `App::show` drew the bars that the strips beside the content continue.
struct Bars {
    header_bottom: f32,
    /// The top of the docked sidebar, while it is shown.
    sidebar_top: Option<f32>,
}

/// A change to the list, kept until it is written, so it can be redone on the file a pull brought.
/// Items are found at the `index` they had when the change was made, else by equality
/// (`find_item`), so a change whose item the pull changed or removed is not redone.
#[derive(Clone)]
enum Change {
    Add(TodoItem),
    /// Adds `item` as a sub-item of `parent`, the item as it was at `index`. `uuid` is the one the
    /// parent has or receives, made with the change so a redo writes the same one.
    AddSub {
        index: usize,
        parent: TodoItem,
        item: TodoItem,
        uuid: Uuid,
    },
    /// Moves the item, as it was at `index`, with its sub-items: to the top level for `None`, else
    /// under the parent, as it was at its index, with the uuid it has or receives (made with the
    /// change, so a redo writes the same one).
    SetParent {
        index: usize,
        item: TodoItem,
        parent: Option<(usize, TodoItem, Uuid)>,
    },
    /// `seed` makes a redone completion write the same uuids. `completing`: the items the
    /// completion takes, as they were, in file order; empty for a reopening.
    Toggle {
        index: usize,
        item: TodoItem,
        seed: Uuid,
        completing: Vec<TodoItem>,
    },
    Edit {
        index: usize,
        original: TodoItem,
        edited: TodoItem,
    },
    /// `removing`: the item and its sub-items, as the confirmation counted them.
    Delete {
        index: usize,
        original: TodoItem,
        removing: Vec<TodoItem>,
    },
    /// The arriving half of move `id`: appends `items` to the target as they are here, the moved
    /// item already without its `sub:`; `from` is the source's tab label.
    MoveIn {
        items: Vec<TodoItem>,
        from: String,
        id: u64,
    },
    /// The leaving half of move `id`: removes the item and its sub-items from the source, as
    /// `Delete` does; `to` is the target's tab label. `edited` is the item with the edit dialog's
    /// fields, kept if the move fails.
    MoveOut {
        index: usize,
        original: TodoItem,
        edited: TodoItem,
        removing: Vec<TodoItem>,
        to: String,
        id: u64,
    },
    /// Moves the item trees done before `cutoff` to the file's archive. Nothing changes in the
    /// list until `OpenFile::flush` archives, which fills `archived` with the items moved; a
    /// filled one stays pending when the save after it fails.
    Archive {
        cutoff: NaiveDate,
        archived: Vec<TodoItem>,
    },
    /// Takes the uuid off every item that repeats an earlier item's.
    RemoveRepeatedUuids,
    /// Takes the `sub:` off every item on a link cycle.
    RemoveLinkCycles,
    /// Takes the `sub:` off every item whose parent is not in the file.
    RemoveMissingParents,
}

impl Change {
    /// Applies the change to `library`; false when its item is not there as it was.
    fn redo(&self, library: &mut TodoLibrary) -> bool {
        match self {
            // Sets the creation date when the item has none.
            Change::Add(item) => library.add_item(item.clone()),
            Change::AddSub {
                index,
                parent,
                item,
                uuid,
            } => {
                let Some(index) = find_item(&library.items, *index, parent) else {
                    return false;
                };
                if library
                    .add_sub_item(index, item.clone(), Some(*uuid))
                    .is_err()
                {
                    return false;
                }
            }
            Change::SetParent {
                index,
                item,
                parent,
            } => {
                let Some(index) = find_item(&library.items, *index, item) else {
                    return false;
                };
                let parent = match parent {
                    Some((at, above, uuid)) => {
                        let Some(at) = find_item(&library.items, *at, above) else {
                            return false;
                        };
                        Some((at, *uuid))
                    }
                    None => None,
                };
                let moved =
                    library.set_parent(index, parent.map(|(at, _)| at), parent.map(|(_, u)| u));
                if moved.is_err() {
                    return false;
                }
            }
            Change::Toggle {
                index,
                item,
                seed,
                completing,
            } => {
                let Some(index) = find_item(&library.items, *index, item) else {
                    return false;
                };
                if item.done {
                    library.uncomplete_item(index);
                } else if completion_takes(library, index) != *completing {
                    return false;
                } else {
                    // Appends the next occurrence of a recurring item.
                    library.complete_item_seeded(index, *seed);
                }
            }
            Change::Edit {
                index,
                original,
                edited,
            } => {
                let Some(index) = find_item(&library.items, *index, original) else {
                    return false;
                };
                library.items[index] = edited.clone();
            }
            // Not through `add_item`, which gives an item without one a creation date: a move
            // adds none.
            Change::MoveIn { items, .. } => {
                // A pull may have brought one of the uuids into the target since the move.
                if holds_uuid(library, items) {
                    return false;
                }
                library.items.extend(items.iter().cloned());
            }
            // Written to the archive before a failed save: kept out of the list read again. Never
            // dropped, or the commit would leave the archive file out.
            Change::Archive { archived, .. } => {
                for item in archived {
                    if let Some(index) = library.items.iter().position(|i| i == item) {
                        library.items.remove(index);
                    }
                }
            }
            Change::Delete {
                index,
                original,
                removing,
            }
            | Change::MoveOut {
                index,
                original,
                removing,
                ..
            } => {
                let Some(index) = find_item(&library.items, *index, original) else {
                    return false;
                };
                if library.clone().remove_item(index).as_ref() != Some(removing) {
                    return false;
                }
                library.remove_item(index);
            }
            // Also when a pull brought the fix: the save then changes nothing and commits nothing.
            Change::RemoveRepeatedUuids => {
                library.remove_repeated_uuids();
            }
            Change::RemoveLinkCycles => {
                library.remove_link_cycles();
            }
            Change::RemoveMissingParents => {
                library.remove_missing_parents();
            }
        }
        true
    }

    /// The cutoff of an archive not written yet.
    fn due_archive(&self) -> Option<NaiveDate> {
        match self {
            Change::Archive { cutoff, archived } if archived.is_empty() => Some(*cutoff),
            _ => None,
        }
    }

    fn move_out(&self) -> Option<u64> {
        match self {
            Change::MoveOut { id, .. } => Some(*id),
            _ => None,
        }
    }

    /// What the commit of this change says, from copies of its items; `None` for a move of no
    /// items, which writes nothing.
    fn describe(&self) -> Option<rtmsync::Change> {
        Some(match self {
            Change::Add(item) | Change::AddSub { item, .. } => rtmsync::Change::Add(item.clone()),
            Change::Toggle { item, .. } if item.done => rtmsync::Change::Uncomplete(item.clone()),
            Change::Toggle { item, .. } => rtmsync::Change::Complete(item.clone()),
            Change::SetParent { item, .. } => rtmsync::Change::Move(item.clone()),
            Change::Edit { original, .. } => rtmsync::Change::Edit(original.clone()),
            Change::Delete { original, .. } => rtmsync::Change::Delete(original.clone()),
            Change::MoveIn { items, from, .. } => rtmsync::Change::MoveFrom {
                item: items.first()?.clone(),
                from: from.clone(),
            },
            Change::MoveOut { original, to, .. } => rtmsync::Change::MoveTo {
                item: original.clone(),
                to: to.clone(),
            },
            Change::Archive { archived, .. } => rtmsync::Change::Archive(archived.clone()),
            Change::RemoveRepeatedUuids => rtmsync::Change::RemoveRepeatedUuids,
            Change::RemoveLinkCycles => rtmsync::Change::RemoveLinkCycles,
            Change::RemoveMissingParents => rtmsync::Change::RemoveMissingParents,
        })
    }
}

/// The items completing the item at `index` takes, as they are now, in file order.
fn completion_takes(library: &TodoLibrary, index: usize) -> Vec<TodoItem> {
    let completion = library.clone().complete_item(index).unwrap_or_default();
    completion
        .completed
        .iter()
        .map(|&i| library.items[i].clone())
        .collect()
}

/// The title of `complete_question` for an item with `subs` open sub-items.
fn complete_title(subs: usize) -> String {
    match subs {
        1 => "Complete this item and its 1 open sub-item?".to_owned(),
        n => format!("Complete this item and its {n} open sub-items?"),
    }
}

/// Whether `library` holds the uuid of one of `items`.
fn holds_uuid(library: &TodoLibrary, items: &[TodoItem]) -> bool {
    items
        .iter()
        .filter_map(|item| item.uuid)
        .any(|uuid| library.items.iter().any(|item| item.uuid == Some(uuid)))
}

/// `index` while `item` is still there, so the clicked one of two identical lines is the one
/// changed; else the first item equal to it, for a list a pull or an earlier change renumbered.
fn find_item(items: &[TodoItem], index: usize, item: &TodoItem) -> Option<usize> {
    if items.get(index) == Some(item) {
        return Some(index);
    }
    items.iter().position(|i| i == item)
}

/// The name to show for the file at `path`: its file name, or the whole path when it has none.
fn file_name_of(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The name of `vcs` as the UI shows it.
fn vcs_label(vcs: rtmsync::Vcs) -> &'static str {
    match vcs {
        rtmsync::Vcs::Git => "Git",
        rtmsync::Vcs::Pijul => "Pijul",
    }
}

/// Loads every file of the saved session, in its order, and finds the one `file_name` names (else
/// the first). A file that fails to load keeps its place with the error in its line.
fn open_session(config: &mut AppConfig) -> (Vec<OpenFile>, Option<PathBuf>) {
    let mut files: Vec<OpenFile> = Vec::new();
    for entry in config.files.clone() {
        let file = match load_library(Path::new(&entry.path)) {
            // Entries are looked up by the resolved path from now on; written with the next
            // save, not now. Two entries for one file would open two tabs that overwrite
            // each other, so the second is dropped.
            Ok(library) => {
                config.rename(&entry.path, &library.file_name);
                if files
                    .iter()
                    .any(|file| file.is(Path::new(&library.file_name)))
                {
                    continue;
                }
                OpenFile::loaded(library, entry.name)
            }
            Err(e) => OpenFile {
                error: Some(e),
                ..OpenFile::new(PathBuf::from(&entry.path), entry.name)
            },
        };
        files.push(file);
    }
    let named = |file: &&OpenFile| {
        config
            .file_name
            .as_deref()
            .is_some_and(|name| file.is(Path::new(name)))
    };
    let active = files.iter().find(named).or(files.first());
    let active = active.map(|file| file.path.clone());
    (files, active)
}

/// The write lock on `target` if it can be had within about 10 ms, without waiting longer: `None`
/// while another rtm process holds it. A lock just released can look held for a moment, while a
/// process another thread is starting (git, for a worker) still has the lock file open until it
/// runs its program, so a few quick attempts are made.
pub fn try_lock_briefly(locks: &LockDir, target: &Path) -> std::io::Result<Option<WriteLock>> {
    for _ in 0..10 {
        if let Some(lock) = locks.try_acquire(target)? {
            return Ok(Some(lock));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    locks.try_acquire(target)
}

/// A file's modification time and size, to notice a change another program made; `None` when it
/// cannot be read.
fn disk_state(path: &Path) -> Option<(SystemTime, u64)> {
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.modified().ok()?, metadata.len()))
}

/// `path` resolved (symlinks, `..`) as `canonicalize` does, in the plain Windows form
/// (`C:\…`, not `\\?\C:\…`): the form the app shows, saves and compares.
fn resolve(path: &Path) -> std::io::Result<PathBuf> {
    path.canonicalize().map(|path| config::plain_path(&path))
}

/// `path` is the `PathBuf` from the file dialog, with no string or URI conversion in between.
fn load_library(path: &Path) -> Result<TodoLibrary, String> {
    // Before `resolve`, which would replace the link with its target.
    todotxt::refuse_symlink(path).map_err(|e| e.to_string())?;
    let canonical = resolve(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut library = TodoLibrary::new(canonical.to_string_lossy().into_owned());
    library
        .load()
        .map_err(|e| format!("{}: {e}", canonical.display()))?;
    Ok(library)
}

enum NoticeAction {
    Download,
    Close,
}

/// The strip under the title bar that offers a newer release: Download opens its page,
/// the close button hides the strip for the rest of the run.
fn update_notice(ui: &mut Ui, p: &Palette, notice: &Notice) -> Option<NoticeAction> {
    let mut clicked = None;
    Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(Margin::symmetric(20, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                // The text wraps in what Download and the close button leave; the button is
                // measured with room to spare.
                let spacing = ui.spacing().item_spacing.x;
                let download = ui
                    .painter()
                    .layout_no_wrap("Download".to_owned(), theme::bold(12.6), p.text)
                    .size()
                    .x;
                let close = theme::hit_size(ui, egui::Vec2::splat(16.0)).x;
                let room = ui.available_width() - download - 32.0 - close - 3.0 * spacing;
                ui.scope(|ui| {
                    ui.set_max_width(room.max(0.0));
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{TITLE} {} is available", notice.version))
                                .size(12.6)
                                .color(p.text),
                        )
                        .wrap(),
                    );
                });
                if theme::primary_button(ui, "Download").clicked() {
                    clicked = Some(NoticeAction::Download);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::close_button(ui, p, "Close the update notice", true).clicked() {
                        clicked = Some(NoticeAction::Close);
                    }
                });
            });
        });
    clicked
}

/// One sidebar section: a header that collapses it and a row per tag (its text, open-item
/// count and whether it is selected), the tag a selectable button in `color` (muted when no open
/// item carries it) and the count at the right. Returns whether the header was clicked, which
/// flips `collapsed`, and the index of a clicked tag.
fn tag_section(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    tags: &[(String, usize, bool)],
    color: Color32,
    collapsed: &mut bool,
) -> (bool, Option<usize>) {
    let mut clicked_tag = None;
    let section = egui::CollapsingHeader::new(RichText::new(title).size(12.6).strong())
        .id_salt(title)
        .open(Some(!*collapsed))
        .show(ui, |ui| {
            if tags.is_empty() {
                let none = format!("No {}", title.to_lowercase());
                ui.label(RichText::new(none).size(12.6).color(p.muted));
            }
            for (i, (tag, open, selected)) in tags.iter().enumerate() {
                ui.horizontal(|ui| {
                    // Room for the count, so a long name is cut short instead of hiding it.
                    let width = ui.available_width() - 32.0;
                    ui.scope(|ui| {
                        ui.set_max_width(width);
                        let color = if *open == 0 { p.muted } else { color };
                        let name = RichText::new(tag).size(12.6).color(color);
                        let min = theme::hit_size(ui, egui::Vec2::ZERO);
                        let button = egui::Button::selectable(*selected, name)
                            .min_size(min)
                            .truncate();
                        if ui.add(button).on_hover_text(tag).clicked() {
                            clicked_tag = Some(i);
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(open.to_string()).size(12.6).color(p.muted));
                    });
                });
            }
        });
    let header = section.header_response.clicked();
    if header {
        *collapsed = !*collapsed;
    }
    (header, clicked_tag)
}

/// Removes `tag` from `selection` when it is there (by `name`, case-insensitively), else adds it.
fn toggle_tag<T: Clone>(selection: &mut Vec<T>, tag: &T, name: fn(&T) -> &str) {
    match selection.iter().position(|t| same_tag(name(t), name(tag))) {
        Some(at) => {
            selection.remove(at);
        }
        None => selection.push(tag.clone()),
    }
}

enum HeaderAction {
    Sync,
    Sidebar,
    Chooser,
    Menu(MenuAction),
}

/// The entries of the title bar's menu, also reached by their shortcuts.
#[derive(Clone, Copy)]
enum MenuAction {
    Files,
    NewFile,
    LoadFile,
    Archive,
    Settings,
    About,
    Quit,
}

const TITLE: &str = "Rusty Todo.txt Manager";

/// What the title bar shows of the sync.
enum SyncStatus {
    /// A check or a sync is running: a spinner, named by the text.
    Busy(&'static str),
    /// A failed sync, or why the file does not sync.
    Text(String),
}

/// The title bar: the menu, the title, the sync status and, when `sync`'s second part is set, a
/// Sync now button enabled as it says. `compact`, given where there is no tab strip, is the number
/// of open files, for the button that lists them, and the shown file, which the title then names.
/// `enabled` enables the menu's New File and Load File, and its Archive Done Items. `sidebar` is
/// whether the sidebar is shown, which names its button. `mobile` leaves the menu without file
/// entries and Quit.
fn header(
    ui: &mut Ui,
    p: &Palette,
    (status, sync_button): (Option<&SyncStatus>, Option<bool>),
    compact: Option<(usize, Option<&OpenFile>)>,
    enabled: (bool, bool),
    sidebar: bool,
    mobile: bool,
) -> Option<HeaderAction> {
    let mut clicked = None;
    // 50 px high either way.
    let (margin, height) = if theme::touch(ui) {
        (3, theme::TOUCH)
    } else {
        (12, 26.25)
    };
    Frame::new()
        .fill(p.header)
        .inner_margin(Margin::symmetric(20, margin))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(height);
            ui.horizontal(|ui| {
                // The finger-sized buttons already stand clear of one another's glyphs, and the
                // status needs the room.
                if theme::touch(ui) {
                    ui.spacing_mut().item_spacing.x = 2.0;
                }
                if let Some(action) = menu(ui, enabled, mobile) {
                    clicked = Some(HeaderAction::Menu(action));
                }
                if theme::sidebar_button(ui, sidebar).clicked() {
                    clicked = Some(HeaderAction::Sidebar);
                }
                // The title gives way to the buttons and the status, which counts with at most
                // 120 px here, so that a long error does not shorten the title in a wide window.
                let spacing = ui.spacing().item_spacing.x;
                let width = |ui: &Ui, text: &str, font: egui::FontId| {
                    ui.painter()
                        .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
                        .size()
                        .x
                };
                let small = egui::FontId::proportional(12.6);
                let sync_width = sync_button.map_or(0.0, |_| {
                    spacing + 8.0 + width(ui, "Sync now", small.clone())
                });
                let status_width = match status {
                    None => 0.0,
                    Some(SyncStatus::Busy(_)) => spacing + 16.0,
                    Some(SyncStatus::Text(text)) => {
                        let first = text.lines().next().unwrap_or_default();
                        spacing + width(ui, first, small.clone()).min(120.0)
                    }
                };
                let count_width = compact.map_or(0.0, |(count, _)| {
                    let size = egui::vec2(theme::count_width(ui, count), 26.0);
                    spacing + theme::hit_size(ui, size).x
                });
                let room = ui.available_width() - sync_width - status_width - count_width;
                let title = |text: &str, color: Color32| {
                    RichText::new(text).font(theme::bold(17.5)).color(color)
                };
                if let Some(file) = compact.and_then(|(_, file)| file) {
                    // The name keeps 80 px, so beside a long status it is the status that is cut.
                    let room = room.max((room + status_width).min(80.0));
                    // Under 24 px only a lone ellipsis would show.
                    if room >= 24.0 {
                        let color = if file.error.is_some() {
                            p.due
                        } else {
                            Color32::WHITE
                        };
                        ui.allocate_ui(egui::vec2(room, 26.0), |ui| {
                            ui.add(
                                egui::Label::new(title(&file.name, color))
                                    .truncate()
                                    .show_tooltip_when_elided(false),
                            )
                            .on_hover_text(tab_hover(file));
                        });
                    }
                } else if width(ui, TITLE, theme::bold(17.5)) <= room {
                    ui.label(title(TITLE, Color32::WHITE));
                } else {
                    ui.label(title("RTM", Color32::WHITE));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // First, so it stands at the right edge.
                    if let Some((count, _)) = compact
                        && theme::count_button(ui, count).clicked()
                    {
                        clicked = Some(HeaderAction::Chooser);
                    }
                    if let Some(enabled) = sync_button {
                        let button = egui::Button::new(
                            RichText::new("Sync now").size(12.6).color(Color32::WHITE),
                        )
                        .frame(false);
                        if ui.add_enabled(enabled, button).clicked() {
                            clicked = Some(HeaderAction::Sync);
                        }
                    }
                    match status {
                        Some(SyncStatus::Busy(name)) => {
                            theme::spinner(ui, 16.0, egui::Color32::WHITE, name)
                                .on_hover_text(*name);
                        }
                        Some(SyncStatus::Text(status)) => {
                            // git's errors run to several lines; the first, cut to the room that
                            // is left, shows, the rest on hover.
                            let first = status.lines().next().unwrap_or_default();
                            ui.add(
                                egui::Label::new(
                                    RichText::new(first).size(12.6).color(Color32::WHITE),
                                )
                                .truncate()
                                .show_tooltip_when_elided(false),
                            )
                            .on_hover_text(status);
                        }
                        None => {}
                    }
                });
            });
        });
    clicked
}

/// The shade over the window while the exit waits, with a spinner and what to do to leave at
/// once. Escape and a click on the shade do nothing.
fn exit_overlay(ctx: &egui::Context) {
    egui::Modal::new(egui::Id::unique("exit-overlay"))
        .frame(Frame::NONE)
        .backdrop_color(theme::BACKDROP)
        .show(ctx, |ui| {
            ui.set_width(theme::fit_width(ctx, 420.0));
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.vertical_centered(|ui| {
                theme::spinner(ui, 48.0, egui::Color32::WHITE, "Exiting");
                ui.label(
                    RichText::new("Saving and syncing…")
                        .font(theme::bold(17.5))
                        .color(Color32::WHITE),
                );
                ui.label(
                    RichText::new("Close the window again to exit without waiting for the sync.")
                        .size(12.6)
                        .color(Color32::WHITE),
                );
            });
        });
}

/// The menu button and its popup: New File, Load File, Archive Done Items, Settings, About and
/// Quit, with their shortcuts. On a `mobile` platform: Files, Archive Done Items, Settings and
/// About.
fn menu(
    ui: &mut Ui,
    (files_enabled, archive_enabled): (bool, bool),
    mobile: bool,
) -> Option<MenuAction> {
    let button = theme::menu_button(ui);
    let mut chosen = None;
    egui::Popup::menu(&button).show(|ui| {
        if mobile {
            menu_entry(ui, true, MenuAction::Files, &mut chosen, false);
        } else {
            file_entries(ui, files_enabled, &mut chosen);
        }
        ui.separator();
        menu_entry(
            ui,
            archive_enabled,
            MenuAction::Archive,
            &mut chosen,
            !mobile,
        );
        ui.separator();
        menu_entry(ui, true, MenuAction::Settings, &mut chosen, !mobile);
        menu_entry(ui, true, MenuAction::About, &mut chosen, !mobile);
        if !mobile {
            ui.separator();
            menu_entry(ui, true, MenuAction::Quit, &mut chosen, true);
        }
    });
    chosen
}

/// New File and Load File, in the menu and in the tab strip's `+` popup.
fn file_entries(ui: &mut Ui, enabled: bool, chosen: &mut Option<MenuAction>) {
    menu_entry(ui, enabled, MenuAction::NewFile, chosen, true);
    menu_entry(ui, enabled, MenuAction::LoadFile, chosen, true);
}

/// One entry of the menu; `shortcuts` shows its shortcut beside it.
fn menu_entry(
    ui: &mut Ui,
    enabled: bool,
    action: MenuAction,
    chosen: &mut Option<MenuAction>,
    shortcuts: bool,
) {
    let (text, shortcut) = match action {
        MenuAction::Files => ("Files…", None),
        MenuAction::NewFile => ("New File…", Some(&NEW_FILE)),
        MenuAction::LoadFile => ("Load File…", Some(&LOAD_FILE)),
        MenuAction::Archive => ("Archive Done Items", None),
        MenuAction::Settings => ("Settings…", Some(&SETTINGS)),
        MenuAction::About => ("About", None),
        MenuAction::Quit => ("Quit", Some(&QUIT)),
    };
    let mut button = egui::Button::new(text);
    if let Some(shortcut) = shortcut.filter(|_| shortcuts) {
        button = button.shortcut_text(shortcut_text(ui.ctx(), shortcut));
    }
    if ui.add_enabled(enabled, button).clicked() {
        *chosen = Some(action);
        // A popup closes itself on a pointer click only, not on a keyboard pick.
        ui.close();
    }
}

/// What was clicked in the tab strip: a tab, its close button, its context menu's Rename tab, or an
/// entry of the `+` popup.
enum TabAction {
    Switch(PathBuf),
    Close(PathBuf),
    Rename(PathBuf),
    ArchiveSettings(PathBuf),
    Menu(MenuAction),
}

/// How the edit of a tab's name ended: kept (Enter or a click elsewhere) or cancelled (Escape).
enum RenameEnd {
    Keep,
    Cancel,
}

/// What the tab strip reports: what was clicked, how a rename ended, and where the shown tab is,
/// to join it to the page below.
struct TabStrip {
    clicked: Option<TabAction>,
    rename: Option<RenameEnd>,
    shown: Option<egui::Rect>,
}

/// What was clicked in the content area: in the tab strip, in the list, or New File or Load File
/// on the page shown while no file is open.
enum Clicked {
    Tab(TabAction),
    Row(RowAction),
    Menu(MenuAction),
    FixUuids,
    FixCycles,
    FixParents,
    /// The discard button of the closed file at this path.
    Discard(PathBuf),
}

/// The tab of `file`, painted: its name (red while it has a file line), the full path on hover,
/// and a close button shown while the pointer is over the tab. The shown tab has the page's fill
/// and border, the others a faint fill, stronger under the pointer. A right click opens its
/// context menu (Rename tab). With `editing`, a text field edits the name in place of the label.
/// Returns what was clicked and how an edit ended, with the tab's response.
fn tab(
    ui: &mut Ui,
    p: &Palette,
    file: &OpenFile,
    active: bool,
    closable: bool,
    editing: Option<&mut String>,
) -> egui::InnerResponse<(Option<TabAction>, Option<RenameEnd>)> {
    let color = if file.error.is_some() {
        p.due
    } else if active {
        p.text
    } else {
        p.muted
    };
    let font = if active {
        theme::bold(12.6)
    } else {
        egui::FontId::proportional(12.6)
    };
    let text = editing.as_deref().unwrap_or(&file.name).clone();
    let galley = ui.painter().layout_no_wrap(text, font.clone(), color);
    // While editing, room for the cursor, and a minimum so a short name is easy to click into.
    let width = if editing.is_some() {
        galley.size().x.max(80.0) + 8.0
    } else {
        galley.size().x
    };
    let touch = theme::touch(ui);
    // 12 px before the name, 6 px to the close button (16 px), 8 px after it. A finger needs the
    // name's part and the close button's each `TOUCH` wide.
    let size = if touch {
        egui::vec2(
            (12.0 + width + 6.0).max(theme::TOUCH) + theme::TOUCH,
            theme::TOUCH,
        )
    } else {
        egui::vec2(12.0 + width + 6.0 + 16.0 + 8.0, 32.0)
    };
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let mut menu = None;
    response.context_menu(|ui| {
        if ui.button("Rename tab").clicked() {
            menu = Some(TabAction::Rename(file.path.clone()));
            ui.close();
        }
        if ui.button("Archive Settings…").clicked() {
            menu = Some(TabAction::ArchiveSettings(file.path.clone()));
            ui.close();
        }
    });
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Tab, true, &file.name));
    // egui reports `selected` as toggled; a tab is selected.
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_selected(active));
    let response = response.on_hover_text(tab_hover(file));
    let pointer = response.contains_pointer();
    let corners = egui::CornerRadius {
        nw: 6,
        ne: 6,
        sw: 0,
        se: 0,
    };
    if active {
        ui.painter().rect(
            rect,
            corners,
            p.panel,
            Stroke::new(1.0, p.border),
            egui::StrokeKind::Inside,
        );
    } else {
        // A faint fill makes each tab a unit; stronger under the pointer.
        let fill = p.border.gamma_multiply(if pointer { 0.7 } else { 0.35 });
        ui.painter().rect_filled(rect, corners, fill);
    }
    let mut rename = None;
    if let Some(text) = editing {
        // The field's 4 px margin keeps the text where the label stands.
        let height = if touch { theme::TOUCH } else { 22.0 };
        let field = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 8.0, rect.center().y - height / 2.0),
            egui::vec2(width + 8.0, height),
        );
        rename = rename_field(ui, field, text, &file.path, font);
    } else {
        let text_at = egui::pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(text_at, galley, color);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(2.0),
            4.0,
            Stroke::new(1.0, p.focus),
            egui::StrokeKind::Inside,
        );
    }
    let close_size = theme::hit_size(ui, egui::Vec2::splat(16.0));
    let close_rect = egui::Rect::from_center_size(
        // 8 px from the tab's edge as drawn, or the hit area flush with it.
        egui::pos2(
            rect.right() - (close_size.x / 2.0).max(16.0),
            rect.center().y,
        ),
        close_size,
    );
    let name = format!("Close {}", file.name);
    // A child of its own, so the parent's cursor stays after the tab.
    let mut close_ui = ui.new_child(egui::UiBuilder::new().max_rect(close_rect));
    if !closable {
        close_ui.disable();
    }
    // Always drawn for a finger, which leaves no pointer over the tab.
    let close = theme::close_button(&mut close_ui, p, &name, pointer || touch);
    let clicked = if close.clicked() {
        Some(TabAction::Close(file.path.clone()))
    } else if response.clicked() {
        Some(TabAction::Switch(file.path.clone()))
    } else {
        menu
    };
    egui::InnerResponse::new((clicked, rename), response)
}

/// The hover text of a tab: the file's path, then its error.
fn tab_hover(file: &OpenFile) -> String {
    // The load errors start with the path already.
    let path = file.path.display().to_string();
    match &file.error {
        Some(error) if error.contains(&path) => error.clone(),
        Some(error) => format!("{path}\n{error}"),
        None => path,
    }
}

/// The text field that edits the name of the file at `path`, in `rect`, focused with the whole name
/// selected in its first frame. Returns how the edit ended.
fn rename_field(
    ui: &mut Ui,
    rect: egui::Rect,
    text: &mut String,
    path: &Path,
    font: egui::FontId,
) -> Option<RenameEnd> {
    let mut field_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    // The hint, also the field's accessible name, is the label an empty name gives.
    let mut field = egui::TextEdit::singleline(text)
        .hint_text(file_name_of(path))
        .font(font)
        .margin(egui::Margin::symmetric(4, 2))
        // Less the margin on both sides.
        .desired_width(rect.width() - 8.0);
    if theme::touch(&field_ui) {
        field = field
            .min_size(egui::vec2(0.0, rect.height()))
            .align(egui::Align2::LEFT_CENTER);
    }
    let mut output = field.show(&mut field_ui);
    theme::field_menu(&field_ui, &output.response);
    if output.response.lost_focus() {
        // Escape also ends the focus, so it is checked first.
        return Some(if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            RenameEnd::Cancel
        } else {
            RenameEnd::Keep
        });
    }
    if !output.response.has_focus() {
        // The first frame: focus the field with the whole name selected.
        output.response.request_focus();
        let all = egui::text::CCursorRange::select_all_str(text);
        output.state.cursor.set_char_range(Some(all));
        output.state.store(ui.ctx(), output.response.id);
    }
    None
}

/// Scrolls the tab strip to the shown tab when it becomes the shown one (at startup, on a click, on
/// opening a file), and leaves the strip where the user scrolled it otherwise.
fn scroll_to_once(ui: &Ui, tab: &egui::Response, path: &Path) {
    let id = egui::Id::unique("tabs-scrolled-to");
    let path = path.to_owned();
    if ui.data(|data| data.get_temp::<PathBuf>(id)).as_ref() != Some(&path) {
        tab.scroll_to_me(None);
        ui.data_mut(|data| data.insert_temp(id, path));
    }
}

/// `shortcut` as the menu shows it. egui spells out a key after modifier names ("Ctrl+Comma");
/// its symbol reads better ("Ctrl+,").
fn shortcut_text(ctx: &egui::Context, shortcut: &egui::KeyboardShortcut) -> String {
    let key = shortcut.logical_key;
    ctx.format_shortcut(shortcut)
        .replace(key.name(), key.symbol_or_name())
}

fn empty_state(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add_space(20.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(text).color(p.muted));
    });
}

/// The page while no file is open (first start, or every tab closed): a line, then New File and
/// Load File side by side, so there is an obvious way to start. They run the menu's actions and are
/// disabled while a file dialog is open. Returns the one clicked. On a `mobile` platform the line
/// is followed by one button, Files.
fn start_page(ui: &mut Ui, p: &Palette, files_enabled: bool, mobile: bool) -> Option<MenuAction> {
    if mobile {
        empty_state(ui, p, "No file loaded.");
        ui.add_space(12.0);
        return ui
            .vertical_centered(|ui| theme::primary_button(ui, "Files").clicked())
            .inner
            .then_some(MenuAction::Files);
    }
    empty_state(
        ui,
        p,
        "No file loaded. Create a todo.txt file or load an existing one.",
    );
    ui.add_space(12.0);
    let mut chosen = None;
    // One button on each side of the centre line.
    ui.columns(2, |columns| {
        columns[0].with_layout(Layout::right_to_left(Align::Min), |ui| {
            ui.add_enabled_ui(files_enabled, |ui| {
                if theme::success_button(ui, "New File").clicked() {
                    chosen = Some(MenuAction::NewFile);
                }
            });
        });
        columns[1].with_layout(Layout::left_to_right(Align::Min), |ui| {
            ui.add_enabled_ui(files_enabled, |ui| {
                if theme::primary_button(ui, "Load File").clicked() {
                    chosen = Some(MenuAction::LoadFile);
                }
            });
        });
    });
    chosen
}

#[cfg(test)]
#[path = "tests/app_support_tests.rs"]
mod support_tests;

#[cfg(test)]
#[path = "tests/app_file_tests.rs"]
mod file_tests;

#[cfg(test)]
#[path = "tests/app_edit_tests.rs"]
mod edit_tests;

#[cfg(test)]
#[path = "tests/app_sync_tests.rs"]
mod sync_tests;

#[cfg(test)]
#[path = "tests/app_settings_tests.rs"]
mod settings_tests;

#[cfg(test)]
#[path = "tests/app_ui_tests.rs"]
mod ui_tests;

#[cfg(test)]
#[path = "tests/app_error_tests.rs"]
mod error_tests;

#[cfg(test)]
#[path = "tests/app_tabs_tests.rs"]
mod tabs_tests;

#[cfg(test)]
#[path = "tests/app_move_tests.rs"]
mod move_tests;

#[cfg(test)]
#[path = "tests/app_reload_tests.rs"]
mod reload_tests;

#[cfg(test)]
#[path = "tests/app_lock_tests.rs"]
mod lock_tests;

#[cfg(test)]
#[path = "tests/app_archive_tests.rs"]
mod archive_tests;

#[cfg(test)]
#[path = "tests/app_uuids_tests.rs"]
mod uuids_tests;

#[cfg(test)]
#[path = "tests/app_cycles_tests.rs"]
mod cycles_tests;

#[cfg(test)]
#[path = "tests/app_missing_parents_tests.rs"]
mod missing_parents_tests;

#[cfg(test)]
#[path = "tests/app_sub_items_tests.rs"]
mod sub_items_tests;

#[cfg(test)]
#[path = "tests/app_collapse_tests.rs"]
mod collapse_tests;

#[cfg(test)]
#[path = "tests/app_chooser_tests.rs"]
mod chooser_tests;

#[cfg(test)]
#[path = "tests/app_sidebar_tests.rs"]
mod sidebar_tests;

#[cfg(test)]
#[path = "tests/app_narrow_tests.rs"]
mod narrow_tests;

#[cfg(test)]
#[path = "tests/app_parent_tests.rs"]
mod parent_tests;

#[cfg(test)]
#[path = "tests/app_mobile_tests.rs"]
mod mobile_tests;

#[cfg(test)]
#[path = "tests/app_file_list_tests.rs"]
mod file_list_tests;

#[cfg(test)]
#[path = "tests/app_insets_tests.rs"]
mod insets_tests;

#[cfg(test)]
#[path = "tests/app_low_tests.rs"]
mod low_tests;

#[cfg(test)]
#[path = "tests/app_touch_tests.rs"]
mod touch_tests;

#[cfg(test)]
#[path = "tests/app_clipboard_tests.rs"]
mod clipboard_tests;

#[cfg(test)]
#[path = "tests/app_repos_tests.rs"]
mod repos_tests;

#[cfg(test)]
#[path = "tests/app_access_tests.rs"]
mod access_tests;

#[cfg(test)]
#[path = "tests/app_leave_tests.rs"]
mod leave_tests;

#[cfg(all(test, feature = "linked"))]
#[path = "tests/app_clone_tests.rs"]
mod clone_tests;

#[cfg(test)]
#[path = "tests/app_conflict_tests.rs"]
mod conflict_tests;
