use chrono::Local;
use clap::{Parser, Subcommand, ValueEnum};
use rtmsync::{Checked, Refusal, State, Vcs};
use std::io::Write;
use std::path::{Path, PathBuf};
use todotxt::WriteLock;
use todotxt::{DateFilter, TodoItem, TreeRow};
use todotxt::{SetParentError, TodoLibrary};
use todotxt::{TodoContext, TodoProject};

#[derive(Parser)]
#[command(name = "rtmcli")]
#[command(about = "Rusty Todo.txt Manager CLI")]
#[command(version)]
struct Cli {
    /// Todo.txt file name
    #[arg(short = 'f', long, global = true)]
    file: Option<String>,

    /// Do not commit, pull or push, even in a repository
    #[arg(long, global = true, env = "RTM_NO_SYNC",
          value_parser = clap::builder::BoolishValueParser::new())]
    no_sync: bool,

    /// Version control system to use when the file's directory belongs to several
    #[arg(long, global = true, env = "RTM_VCS", value_enum)]
    vcs: Option<VcsName>,

    /// Commit changes to the file (or, for archive, its archive) made outside rtm, or add an
    /// untracked file, before syncing
    #[arg(long, global = true)]
    commit_changes: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// List items, each sub-item indented under its parent
    List {
        /// List completed items
        #[arg(short, long)]
        completed: bool,

        /// Filters, in any order: +project, @context and one date filter. An item must match all
        /// of them. Date filters: today (due or threshold date today), week (due or threshold date
        /// within the next 7 days), overdue (due before today), future (has a due or threshold
        /// date, and every one it has is after today), all
        #[arg(value_name = "FILTER")]
        filters: Vec<String>,
    },
    /// List the projects in the file with their number of open items
    Projects,
    /// List the contexts in the file with their number of open items
    Contexts,
    /// Add a new item
    Add {
        /// Todo description in Todo.txt format
        description: String,

        /// Add it as a sub-item of this item: its number as shown by `list` (with --filter, by
        /// `list` with those filters), or its UUID
        #[arg(short, long, value_name = "ID")]
        parent: Option<String>,

        /// The filters given to `list` when the number was read from a filtered list, as one
        /// argument, for example --filter '+work today'
        #[arg(long, value_name = "FILTERS", requires = "parent")]
        filter: Option<String>,
    },
    /// Move an item and its sub-items under another item, or to the top level
    Move {
        /// Item number as shown by `list` (with --filter, by `list` with those filters), or a UUID
        id: String,

        /// Move it under this item: its number as shown by `list` (with --filter, by `list` with
        /// those filters), or its UUID
        #[arg(
            short,
            long,
            value_name = "ID",
            required_unless_present = "top",
            conflicts_with = "top"
        )]
        parent: Option<String>,

        /// Move it to the top level
        #[arg(long)]
        top: bool,

        /// The filters given to `list` when the number was read from a filtered list, as one
        /// argument, for example --filter '+work today'
        #[arg(long, value_name = "FILTERS")]
        filter: Option<String>,
    },
    /// Complete items and their sub-items, by filter or identifier
    Complete {
        /// First arg: filter or identifier; a number is the one `list` shows (with --filter, the
        /// one `list` shows with those filters)
        arg1: String,

        /// Second arg: optional index or identifier
        arg2: Option<String>,

        /// The filters given to `list` when the number was read from a filtered list, as one
        /// argument, for example --filter '+work today'
        #[arg(long, value_name = "FILTERS")]
        filter: Option<String>,
    },
    /// Delete an item and its sub-items
    Delete {
        /// Item number as shown by `list` (or `list -c` with -c; with --filter, by `list` with
        /// those filters), or a UUID
        id: String,

        /// The number counts completed items
        #[arg(short, long)]
        completed: bool,

        /// The filters given to `list` when the number was read from a filtered list, as one
        /// argument, for example --filter '+work today'
        #[arg(long, value_name = "FILTERS")]
        filter: Option<String>,

        /// Do not ask for confirmation
        #[arg(short, long)]
        yes: bool,
    },
    /// Move done items to the file's archive (done.txt next to todo.txt, <name>.done.<ext> for
    /// other files)
    ///
    /// An item and its sub-items move only together: a tree stays in the file until every item in
    /// it is done and, with --older-than, old enough.
    Archive {
        /// Only items completed more than DAYS days ago; a done item without a completion date
        /// counts as old
        #[arg(long, value_name = "DAYS", env = "RTM_ARCHIVE_DAYS")]
        older_than: Option<u32>,
    },
    /// Remove the uuid: tag from every item that repeats an earlier item's uuid
    FixUuids,
    /// Remove the sub: tag from every item on a link cycle
    FixCycles,
    /// Remove the sub: tag from every item whose parent is not in the file
    FixParents,
    /// Pull and push the repository holding the file
    Sync,
    /// Check whether a newer release of rtm exists (the only command that uses the network)
    CheckUpdate {
        /// Release channel: beta is also offered beta releases
        #[arg(long, value_enum, default_value_t = UpdateChannel::Stable)]
        channel: UpdateChannel,
    },
    /// Serve the file to MCP clients (AI assistants) over stdin and stdout
    Mcp,
}

#[derive(ValueEnum, Clone, Copy, PartialEq)]
enum VcsName {
    Git,
    Pijul,
}

impl VcsName {
    fn vcs(self) -> Vcs {
        match self {
            VcsName::Git => Vcs::Git,
            VcsName::Pijul => Vcs::Pijul,
        }
    }
}

#[derive(ValueEnum, Clone, Copy, PartialEq)]
enum UpdateChannel {
    Stable,
    Beta,
}

#[cfg(feature = "update-check")]
impl From<UpdateChannel> for rtmupdate::Channel {
    fn from(channel: UpdateChannel) -> Self {
        match channel {
            UpdateChannel::Stable => rtmupdate::Channel::Stable,
            UpdateChannel::Beta => rtmupdate::Channel::Beta,
        }
    }
}

/// Prints whether a newer release exists and exits: 0 with an answer, 1 when the check failed.
#[cfg(feature = "update-check")]
fn check_update(channel: UpdateChannel) -> ! {
    let version = env!("CARGO_PKG_VERSION");
    match rtmupdate::check(version, channel.into()) {
        Ok(Some(release)) => println!("rtm {} is available: {}", release.version, release.url),
        Ok(None) => println!("rtmcli {version} is up to date"),
        Err(e) => {
            eprintln!("Error: {e}");
            std::process::exit(1);
        }
    }
    std::process::exit(0);
}

/// Builds without the update check (the Nix package) keep the command, to say how to update.
#[cfg(not(feature = "update-check"))]
fn check_update(_channel: UpdateChannel) -> ! {
    println!(
        "This build of rtmcli has no update check; update it through the package manager that \
         installed it (for Nix, the flake input)."
    );
    std::process::exit(0);
}

/// Serves the file from `-f` or `$TODOTXT` to an MCP client over stdio, then exits. There is no
/// `todo.txt` fallback: the client's working directory is arbitrary.
fn mcp(file: Option<String>, no_sync: bool, vcs: Option<VcsName>) -> ! {
    let Some(file) = file.or_else(|| std::env::var("TODOTXT").ok()) else {
        eprintln!("rtmcli mcp needs the todo.txt file: pass -f FILE or set TODOTXT");
        std::process::exit(2);
    };
    let path = match std::path::absolute(&file) {
        Ok(path) => path,
        Err(e) => {
            eprintln!("Error: '{file}': {e}");
            std::process::exit(2);
        }
    };
    let source = rtmmcp::Source {
        path,
        name: None,
        sync: !no_sync,
        vcs: vcs.map(VcsName::vcs),
    };
    if let Err(e) = rtmmcp::serve(std::sync::Arc::new(move || Ok(vec![source.clone()]))) {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
    std::process::exit(0);
}

/// The repository a todo.txt is synced through: every change is committed, and pushed when the
/// repository has a remote.
struct Repo {
    vcs: Vcs,
    file: PathBuf,
    remote: bool,
}

impl Repo {
    /// The repository holding `file`, when it should be synced: sync is not turned off, the file
    /// is tracked, and its directory belongs to one VCS (or `choice` picks one). With
    /// `commit_changes`, changes made outside rtm are committed first, and an untracked file is
    /// added. Exits on an ambiguous directory, a mismatching `choice`, a conflicted repository,
    /// and outside changes without `commit_changes`.
    fn find(
        file: &str,
        no_sync: bool,
        choice: Option<VcsName>,
        commit_changes: bool,
    ) -> Option<Repo> {
        if no_sync {
            return None;
        }
        let file = PathBuf::from(file);
        let (vcs, state, remote) =
            match rtmsync::check(&file, choice.map(VcsName::vcs), commit_changes) {
                Ok(Checked::Sync { vcs, state, remote }) => (vcs, state, remote),
                Ok(Checked::NotVersioned) => return None,
                Ok(Checked::Untracked(vcs)) => {
                    eprintln!(
                        "'{}' is not tracked by {vcs:?}; run with --commit-changes to add it and \
                         sync, or ignore it in the repository to silence this",
                        file.display()
                    );
                    return None;
                }
                Ok(Checked::Unavailable(e)) => {
                    eprintln!("Not syncing: {e}");
                    return None;
                }
                Err(Refusal::NotChosen { found, chosen }) => {
                    eprintln!(
                        "'{}' is in a {found:?} repository, not {chosen:?}",
                        file.display()
                    );
                    std::process::exit(2);
                }
                Err(Refusal::Ambiguous(found)) => {
                    eprintln!(
                        "'{}' is in a directory used by {found:?}; choose one with --vcs or \
                         RTM_VCS",
                        file.display()
                    );
                    std::process::exit(2);
                }
                Err(Refusal::Conflicted(_)) => conflicted(&file),
                Err(Refusal::Modified) => {
                    eprintln!(
                        "'{}' has changes not committed by rtm (made by hand, or with \
                         --no-sync); commit or revert them, or run with --commit-changes",
                        file.display()
                    );
                    std::process::exit(1);
                }
            };
        let message = match state {
            State::Modified => Some("rtm: commit outside changes".to_owned()),
            State::Untracked => Some(format!(
                "rtm: track {}",
                file.file_name().unwrap_or_default().to_string_lossy()
            )),
            State::Clean | State::Ignored => None,
        };
        if let Some(message) = message
            && let Err(e) = vcs.commit(&file, &message)
        {
            eprintln!("Not committed: {e}");
            std::process::exit(1);
        }
        Some(Repo { vcs, file, remote })
    }

    /// Pulls and pushes when there is a remote. Returns whether it synced; a failure other than
    /// a conflict is only a warning, since the file is still saved and committed locally.
    fn sync(&self) -> bool {
        if !self.remote {
            return false;
        }
        match self.vcs.sync(&self.file) {
            Ok(()) => true,
            Err(rtmsync::Error::Conflict) => conflicted(&self.file),
            Err(e) => {
                eprintln!("Not synced: {e}");
                false
            }
        }
    }

    fn commit_and_sync(&self, message: &str) {
        self.commit_files_and_sync(&[&self.file], message);
    }

    fn commit_files_and_sync(&self, files: &[&Path], message: &str) {
        if let Err(e) = self.vcs.commit_files(files, message) {
            eprintln!("Not committed: {e}");
            return;
        }
        self.sync();
    }

    /// Exits on changes to `archive` that rtm did not commit, or with `commit_changes` commits
    /// them first, as `find` does for the file, so the archive commit carries only rtm's changes.
    /// A missing archive is not checked: its state cannot be told reliably.
    fn check_archive(&self, archive: &Path, commit_changes: bool) {
        if !archive.exists() {
            return;
        }
        match self.vcs.state(archive) {
            Ok(State::Modified) if !commit_changes => {
                eprintln!(
                    "'{}' has changes not committed by rtm (made by hand, or with --no-sync); \
                     commit or revert them, or run with --commit-changes",
                    archive.display()
                );
                std::process::exit(1);
            }
            Ok(State::Modified) => {
                if let Err(e) = self.vcs.commit(archive, "rtm: commit outside changes") {
                    eprintln!("Not committed: {e}");
                    std::process::exit(1);
                }
            }
            Ok(_) => {}
            Err(e) => eprintln!("Cannot check '{}': {e}", archive.display()),
        }
    }
}

fn conflicted(file: &Path) -> ! {
    eprintln!(
        "The repository holding '{}' has conflicts or a stopped rebase or merge; resolve them by \
         hand, then run rtmcli again",
        file.display()
    );
    std::process::exit(1);
}

/// The write lock rtmapp and the MCP server share, on the file's repository, or on the file
/// outside one: held while this command reads, pulls, changes and commits it, so no other
/// rtm process writes the file meanwhile. Waits for it. A file whose directory does not exist has
/// nothing to protect (the command reports it); any other failure exits when the command writes or
/// pulls (`needed`), and is only a warning for a plain read.
fn lock(file: &str, needed: bool) -> Option<WriteLock> {
    let target = rtmsync::lock_target(Path::new(file));
    match WriteLock::acquire(&target) {
        Ok(lock) => Some(lock),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) if needed => {
            eprintln!("Cannot lock '{}': {e}", target.display());
            std::process::exit(1);
        }
        Err(e) => {
            eprintln!("Warning: cannot lock '{}': {e}", target.display());
            None
        }
    }
}

fn pull_and_reload(repo: Option<&Repo>, lib: &mut TodoLibrary, file_name: &str) {
    if repo.is_some_and(Repo::sync)
        && let Err(e) = lib.load()
    {
        eprintln!("Error loading file '{}': {}", file_name, e);
        std::process::exit(1);
    }
    refuse(broken_links_message(lib, file_name));
}

/// The lines of the items at `indices`, each indented on its own line.
fn indented(lib: &TodoLibrary, indices: &[usize]) -> String {
    indices
        .iter()
        .map(|&i| format!("  {}\n", lib.list_items()[i]))
        .collect()
}

/// What to say about items sharing a uuid, or `None` when every uuid is unique.
fn repeated_uuids_message(lib: &TodoLibrary, file_name: &str) -> Option<String> {
    let groups: Vec<String> = lib
        .repeated_uuids()
        .iter()
        .map(|group| {
            let lines = indented(lib, group);
            format!(
                "items in '{file_name}' share a uuid, so their sub-items cannot be told apart:\n\
                 {lines}Run 'rtmcli fix-uuids' on this file: the first of them keeps the uuid and \
                 the sub-items, and\nthe others lose the tag."
            )
        })
        .collect();
    (!groups.is_empty()).then(|| groups.join("\n"))
}

/// What to say about `sub:` link cycles, or `None` when there is none.
fn link_cycles_message(lib: &TodoLibrary, file_name: &str) -> Option<String> {
    let groups: Vec<String> = lib
        .link_cycles()
        .iter()
        .map(|group| {
            let lines = indented(lib, group);
            format!(
                "sub: links in '{file_name}' form a cycle through:\n\
                 {lines}Run 'rtmcli fix-cycles' on this file: it removes the sub: tag from every \
                 item on a cycle."
            )
        })
        .collect();
    (!groups.is_empty()).then(|| groups.join("\n"))
}

/// What to say about `sub:` tags that name no item, or `None` when there is none.
fn missing_parents_message(lib: &TodoLibrary, file_name: &str) -> Option<String> {
    let missing = lib.missing_parents();
    (!missing.is_empty()).then(|| {
        let lines = indented(lib, &missing);
        format!(
            "sub: in '{file_name}' names a parent that is not in the file, on:\n\
             {lines}Run 'rtmcli fix-parents' on this file: it removes the sub: tag from every \
             such item."
        )
    })
}

/// Why the file takes no change. Repeated uuids come before link cycles, and those before missing
/// parents: one problem at a time.
fn broken_links_message(lib: &TodoLibrary, file_name: &str) -> Option<String> {
    repeated_uuids_message(lib, file_name)
        .or_else(|| link_cycles_message(lib, file_name))
        .or_else(|| missing_parents_message(lib, file_name))
}

/// Stops a write command, when there is a `message`, before it changes anything.
fn refuse(message: Option<String>) {
    if let Some(message) = message {
        eprintln!("Error: {message}\nNothing was changed.");
        std::process::exit(1);
    }
}

fn warn_broken_links(lib: &TodoLibrary, file_name: &str) {
    if let Some(message) = broken_links_message(lib, file_name) {
        eprintln!("Warning: {message}");
    }
}

/// The index of `target` in `lib` after a pull or a question, or exits: the pull or another program
/// changed or removed it meanwhile, and the change the user asked for no longer applies to what
/// they saw.
fn find_again(lib: &TodoLibrary, target: &TodoItem, taken: &[usize]) -> usize {
    let items = lib.list_items();
    if let Some(i) = (0..items.len()).find(|i| items[*i] == *target && !taken.contains(i)) {
        return i;
    }
    eprintln!("'{target}' was changed or removed meanwhile; nothing was changed.");
    if let Some(fresh) = target
        .uuid
        .and_then(|uuid| items.iter().find(|item| item.uuid == Some(uuid)))
    {
        eprintln!("It now reads: {fresh}");
    }
    std::process::exit(1);
}

fn parse_filter(s: &str) -> Option<DateFilter> {
    match s {
        "today" => Some(DateFilter::Today),
        "week" => Some(DateFilter::Week),
        "all" => Some(DateFilter::All),
        "overdue" => Some(DateFilter::Overdue),
        "future" => Some(DateFilter::Future),
        _ => None,
    }
}

/// The rows `list` prints, in tree order: the open or the `completed` items that carry every one
/// of `projects` and `contexts` and match the date `filter` today. An item number is a place in
/// these rows, counted from 1; `list` and every command that takes a number take them from here.
fn list_rows(
    lib: &TodoLibrary,
    completed: bool,
    filter: DateFilter,
    projects: &[TodoProject],
    contexts: &[TodoContext],
) -> Vec<TreeRow> {
    let today = Local::now().date_naive();
    let indices: Vec<usize> = lib
        .filter_items(projects, contexts)
        .into_iter()
        .filter(|&i| lib.items[i].done == completed && filter.matches(&lib.items[i], today))
        .collect();
    lib.tree_order(&indices)
}

/// The index of the item `id` names: a number is a row of `list` (of `list -c` with `completed`),
/// with `filters` a row of `list` with those filters. A UUID is the first item in the file that has
/// it, with `filters` the one of those rows. Exits 1 with the reason otherwise.
fn item_by_id(lib: &TodoLibrary, id: &str, completed: bool, filters: Option<&Filters>) -> usize {
    let rows = || match filters {
        Some((filter, projects, contexts)) => list_rows(
            lib,
            completed,
            filter.unwrap_or_default(),
            projects,
            contexts,
        ),
        None => list_rows(lib, completed, DateFilter::All, &[], &[]),
    };
    if let Ok(n) = id.parse::<usize>() {
        let rows = rows();
        if n == 0 || n > rows.len() {
            eprintln!("Error: Invalid index: {}", n);
            std::process::exit(1);
        }
        rows[n - 1].index
    } else if let Ok(uuid) = id.parse::<uuid::Uuid>() {
        let found = if filters.is_some() {
            rows()
                .iter()
                .map(|row| row.index)
                .find(|&i| lib.items[i].uuid == Some(uuid))
        } else {
            lib.list_items()
                .iter()
                .position(|item| item.uuid == Some(uuid))
        };
        found.unwrap_or_else(|| {
            if filters.is_some() {
                eprintln!("Error: UUID {} is not in the filtered list", uuid);
            } else {
                eprintln!("Error: UUID {} not found", uuid);
            }
            std::process::exit(1);
        })
    } else {
        eprintln!("Error: Invalid arg: {}", id);
        std::process::exit(1);
    }
}

/// The date filter, projects and contexts of `list`'s terms.
type Filters = (Option<DateFilter>, Vec<TodoProject>, Vec<TodoContext>);

/// Sorts `list`'s terms into its date filter, projects and contexts, or exits 2 on an unknown
/// term or a second date filter.
fn list_filters(terms: &[String]) -> Filters {
    let mut filter: Option<(&str, DateFilter)> = None;
    let mut projects = Vec::new();
    let mut contexts = Vec::new();
    for term in terms {
        if let Some(date) = parse_filter(term) {
            if let Some((first, _)) = filter {
                eprintln!("Error: only one date filter, got '{first}' and '{term}'");
                std::process::exit(2);
            }
            filter = Some((term, date));
        } else if let Ok(project) = term.parse() {
            projects.push(project);
        } else if let Ok(context) = term.parse() {
            contexts.push(context);
        } else {
            eprintln!(
                "Error: unknown filter '{term}': use today, week, all, overdue, future, \
                 +project or @context"
            );
            std::process::exit(2);
        }
    }
    (filter.map(|(_, date)| date), projects, contexts)
}

/// The filters of a `--filter` value: the terms given to `list`, as one argument.
fn option_filters(value: &str) -> Filters {
    let terms: Vec<String> = value.split_whitespace().map(String::from).collect();
    list_filters(&terms)
}

fn main() {
    let cli = Cli::parse();
    // Before the file and its repository are looked at: the check reads no file and syncs nothing.
    if let Commands::CheckUpdate { channel } = cli.command {
        check_update(channel);
    }
    // Before the lock and the repository check: the server locks each change itself, and a lock
    // held for its lifetime would stop every other rtm process.
    if let Commands::Mcp = cli.command {
        mcp(cli.file, cli.no_sync, cli.vcs);
    }
    // Before the repository is looked at, so a usage error never commits, syncs or hints first.
    let filters = match &cli.command {
        Commands::List { filters, .. } => Some(list_filters(filters)),
        Commands::Complete {
            arg1,
            arg2,
            filter: Some(filter),
        } => {
            if parse_filter(arg1).is_some() || arg2.is_some() {
                eprintln!(
                    "Error: with --filter, complete takes one number or UUID; put the date filter \
                     inside --filter"
                );
                std::process::exit(2);
            }
            Some(option_filters(filter))
        }
        Commands::Delete {
            filter: Some(filter),
            ..
        }
        | Commands::Add {
            filter: Some(filter),
            ..
        }
        | Commands::Move {
            filter: Some(filter),
            ..
        } => Some(option_filters(filter)),
        _ => None,
    };
    let file_name = cli
        .file
        .unwrap_or_else(|| std::env::var("TODOTXT").unwrap_or_else(|_| "todo.txt".to_string()));
    // Before the lock and the repository, which a symlink would lead to the target's; `add` would
    // also write through it.
    if let Err(e) = todotxt::refuse_symlink(Path::new(&file_name)) {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }

    let mut lib = TodoLibrary::new(file_name.clone());
    // Before the repository check, which may commit and reads the file's state: another rtm
    // process between its save and its commit would look like an outside change. A read that
    // cannot pull (sync off, or no repository) only needs it to see a whole file.
    let writes = matches!(
        cli.command,
        Commands::Add { .. }
            | Commands::Move { .. }
            | Commands::Complete { .. }
            | Commands::Delete { .. }
            | Commands::Archive { .. }
            | Commands::FixUuids
            | Commands::FixCycles
            | Commands::FixParents
            | Commands::Sync
    );
    let may_pull = !cli.no_sync && rtmsync::root(Path::new(&file_name)).is_some();
    let mut held = lock(&file_name, writes || may_pull);
    let repo = Repo::find(&file_name, cli.no_sync, cli.vcs, cli.commit_changes);
    let repo = repo.as_ref();

    match cli.command {
        Commands::List { completed, .. } => {
            let (filter, projects, contexts) = filters.expect("parsed for list above");
            if let Some(repo) = repo {
                repo.sync();
            }
            if let Err(e) = lib.load() {
                eprintln!("Error loading file '{}': {}", file_name, e);
                std::process::exit(1);
            }
            warn_broken_links(&lib, &file_name);

            let rows = list_rows(
                &lib,
                completed,
                filter.unwrap_or_default(),
                &projects,
                &contexts,
            );

            println!("Items in '{}':", file_name);
            let width = rows.len().to_string().len();
            for (i, row) in rows.iter().enumerate() {
                let indent = "  ".repeat(row.depth);
                println!("{:>width$}. {indent}{}", i + 1, lib.items[row.index]);
            }

            if rows.is_empty() {
                println!("No items found.");
            }
        }
        Commands::Projects | Commands::Contexts => {
            if let Some(repo) = repo {
                repo.sync();
            }
            if let Err(e) = lib.load() {
                eprintln!("Error loading file '{}': {}", file_name, e);
                std::process::exit(1);
            }
            warn_broken_links(&lib, &file_name);
            let (kind, tags): (&str, Vec<(String, usize)>) =
                if matches!(cli.command, Commands::Projects) {
                    let tags = lib.projects().into_iter();
                    ("Projects", tags.map(|(p, n)| (p.to_string(), n)).collect())
                } else {
                    let tags = lib.contexts().into_iter();
                    ("Contexts", tags.map(|(c, n)| (c.to_string(), n)).collect())
                };
            println!("{} in '{}':", kind, file_name);
            for (tag, open) in &tags {
                println!("{tag} ({open})");
            }
            if tags.is_empty() {
                println!("No {} found.", kind.to_lowercase());
            }
        }
        Commands::Add {
            description,
            parent,
            ..
        } => {
            if let Err(e) = TodoItem::check_one_line(&description) {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
            let item: TodoItem = description.parse().unwrap_or_else(|e| {
                eprintln!("Error parsing todo: {:?}", e);
                std::process::exit(1);
            });
            if let Err(e) = item.check_links(None) {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
            // The parent is resolved against the file before the pull, then looked up again after
            // it. Without one, a missing file is created.
            let parent = if let Some(id) = &parent {
                if let Err(e) = lib.load() {
                    eprintln!("Error loading file '{}': {}", file_name, e);
                    std::process::exit(1);
                }
                let target =
                    lib.list_items()[item_by_id(&lib, id, false, filters.as_ref())].clone();
                pull_and_reload(repo, &mut lib, &file_name);
                Some((find_again(&lib, &target, &[]), target))
            } else {
                if let Some(repo) = repo {
                    repo.sync();
                }
                if let Err(e) = lib.load()
                    && e.kind() != std::io::ErrorKind::NotFound
                {
                    eprintln!("Error loading file '{}': {}", file_name, e);
                    std::process::exit(1);
                }
                refuse(broken_links_message(&lib, &file_name));
                None
            };
            if let Err(e) = item.check_dates() {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
            match parent {
                Some((index, target)) => {
                    if let Err(e) = lib.add_sub_item(index, item, None) {
                        refuse(Some(format!("{e}: {target}")));
                    }
                }
                None => lib.add_item(item),
            }
            if let Err(e) = lib.save() {
                eprintln!("Error saving file: {}", e);
                std::process::exit(1);
            }
            println!("Added item to '{}'", file_name);
            if let Some(repo) = repo {
                repo.commit_and_sync(&format!("rtm: add {description}"));
            }
        }
        Commands::Move {
            id, parent, top, ..
        } => {
            if let Err(e) = lib.load() {
                eprintln!("Error loading file '{}': {}", file_name, e);
                std::process::exit(1);
            }
            // Both items are resolved against the file before the pull, then looked up again
            // after it.
            let parent = if top { None } else { parent };
            let index = item_by_id(&lib, &id, false, filters.as_ref());
            let parent_index =
                parent.map(|parent| item_by_id(&lib, &parent, false, filters.as_ref()));
            let same = parent_index == Some(index);
            let target = lib.list_items()[index].clone();
            let parent_target = parent_index.map(|p| lib.list_items()[p].clone());
            pull_and_reload(repo, &mut lib, &file_name);
            let index = find_again(&lib, &target, &[]);
            let parent_index = parent_target.as_ref().map(|parent_target| {
                if same {
                    index
                } else {
                    find_again(&lib, parent_target, &[index])
                }
            });
            let before = lib.list_items()[index].sub;
            let sub = match lib.set_parent(index, parent_index, None) {
                Ok(sub) => sub,
                Err(e) => {
                    let line = match (&e, &parent_target) {
                        (SetParentError::Parent(_), Some(parent_target)) => parent_target,
                        _ => &target,
                    };
                    refuse(Some(format!("{e}: {line}")));
                    return;
                }
            };
            if sub == before {
                println!(
                    "Nothing to move in '{}': the item is already there",
                    file_name
                );
                return;
            }
            if let Err(e) = lib.save() {
                eprintln!("Error saving file: {}", e);
                std::process::exit(1);
            }
            println!("Moved item in '{}':", file_name);
            match parent_index {
                Some(parent_index) => {
                    println!("{}", lib.list_items()[parent_index]);
                    println!("  {}", lib.list_items()[index]);
                }
                None => println!("{}", lib.list_items()[index]),
            }
            if let Some(repo) = repo {
                repo.commit_and_sync(&format!("rtm: move {}", target.without_links()));
            }
        }
        Commands::Complete { arg1, arg2, .. } => {
            if let Err(e) = lib.load() {
                eprintln!("Error loading file '{}': {}", file_name, e);
                std::process::exit(1);
            }

            let items = lib.list_items();
            let mut indices_to_complete = Vec::new();

            let arg1_ref = &arg1;
            if filters.is_some() {
                indices_to_complete.push(item_by_id(&lib, arg1_ref, false, filters.as_ref()));
            } else if let Some(filter) = parse_filter(arg1_ref) {
                let filtered_indices: Vec<usize> = list_rows(&lib, false, filter, &[], &[])
                    .iter()
                    .map(|row| row.index)
                    .collect();

                if let Some(ref arg2) = arg2 {
                    if let Ok(index) = arg2.parse::<usize>() {
                        if index > 0 && index <= filtered_indices.len() {
                            indices_to_complete.push(filtered_indices[index - 1]);
                        } else {
                            eprintln!("Invalid index for filter: {}", index);
                            std::process::exit(1);
                        }
                    } else if let Ok(uuid) = arg2.parse::<uuid::Uuid>() {
                        let mut found = false;
                        for &i in &filtered_indices {
                            if items[i].uuid == Some(uuid) {
                                indices_to_complete.push(i);
                                found = true;
                                break;
                            }
                        }
                        if !found {
                            eprintln!("UUID {} not found in filtered list", uuid);
                            std::process::exit(1);
                        }
                    } else {
                        eprintln!("Invalid second arg: {}", arg2);
                        std::process::exit(1);
                    }
                } else {
                    indices_to_complete = filtered_indices;
                }
            } else {
                if let Ok(index) = arg1_ref.parse::<usize>() {
                    let uncompleted: Vec<usize> = list_rows(&lib, false, DateFilter::All, &[], &[])
                        .iter()
                        .map(|row| row.index)
                        .collect();
                    if index > 0 && index <= uncompleted.len() {
                        indices_to_complete.push(uncompleted[index - 1]);
                    } else {
                        eprintln!("Invalid absolute index: {}", index);
                        std::process::exit(1);
                    }
                } else if let Ok(uuid) = arg1_ref.parse::<uuid::Uuid>() {
                    let mut found = false;
                    for (i, item) in items.iter().enumerate() {
                        if item.uuid == Some(uuid) && !item.done {
                            indices_to_complete.push(i);
                            found = true;
                            break;
                        }
                    }
                    if !found {
                        eprintln!("UUID {} not found or already completed", uuid);
                        std::process::exit(1);
                    }
                } else {
                    eprintln!("Invalid arg: {}", arg1);
                    std::process::exit(1);
                }
            }

            // Resolved above against the file before the pull; the same items are looked up again
            // after it, so a pull that renumbered items cannot redirect the change.
            let targets: Vec<TodoItem> = indices_to_complete
                .iter()
                .map(|&i| items[i].clone())
                .collect();
            pull_and_reload(repo, &mut lib, &file_name);
            let mut indices_to_complete = Vec::new();
            for target in &targets {
                let i = find_again(&lib, target, &indices_to_complete);
                indices_to_complete.push(i);
            }

            // Only the selected items that are not below another selected one: the library
            // completes what is below them, so the order of the lines does not matter.
            let tops: Vec<usize> = lib
                .tree_order(&indices_to_complete)
                .into_iter()
                .filter(|row| row.depth == 0)
                .map(|row| row.index)
                .collect();
            // Read before the line is completed.
            let only = match tops.as_slice() {
                [one] => Some(lib.list_items()[*one].without_links()),
                _ => None,
            };
            let trees: Vec<(usize, Vec<usize>)> = tops
                .into_iter()
                .map(|top| (top, lib.complete_item(top).unwrap().completed))
                .collect();
            let count: usize = trees.iter().map(|(_, completed)| completed.len()).sum();

            if !indices_to_complete.is_empty() {
                if let Err(e) = lib.save() {
                    eprintln!("Error saving file: {}", e);
                    std::process::exit(1);
                }
                println!("Completed {count} item(s) in '{file_name}':");
                for (top, completed) in &trees {
                    println!("{}", lib.list_items()[*top]);
                    for &i in completed.iter().filter(|&i| i != top) {
                        println!("  {}", lib.list_items()[i]);
                    }
                }
                let message = match only {
                    Some(item) => format!("rtm: complete {item}"),
                    None => format!("rtm: complete {count} items"),
                };
                if let Some(repo) = repo {
                    repo.commit_and_sync(&message);
                }
            } else {
                println!("No items matched the criteria");
            }
        }
        Commands::Delete {
            id, completed, yes, ..
        } => {
            if let Err(e) = lib.load() {
                eprintln!("Error loading file '{}': {}", file_name, e);
                std::process::exit(1);
            }

            let items = lib.list_items();
            let index = item_by_id(&lib, &id, completed, filters.as_ref());

            // Resolved against the file before the pull, then looked up again after it.
            let target = items[index].clone();
            pull_and_reload(repo, &mut lib, &file_name);
            let index = find_again(&lib, &target, &[]);

            // Taken before the removal renumbers the items: the set remove_item takes, as a tree.
            let shown: Vec<String> = lib
                .tree_order(&lib.sub_tree(index))
                .iter()
                .map(|row| format!("{}{}", "  ".repeat(row.depth), lib.items[row.index]))
                .collect();

            // Removed in memory only; the file is written after confirmation.
            let mut removed = lib.remove_item(index).unwrap();
            // remove_item returns file order, where a sub-item can precede its parent.
            let pos = removed.iter().position(|item| *item == target).unwrap();
            removed.remove(pos);
            println!("Deleting from '{}':", file_name);
            for line in &shown {
                println!("{line}");
            }

            // After the question the repository is checked again: an editor may have left changes,
            // or a pull a conflict, while it waited.
            let mut rechecked = None;
            let asked = !yes;
            if !yes {
                // No other rtm process waits on a person: the lock is released while asking, and the
                // file is read again afterwards.
                drop(held.take());
                print!("Delete? [y/N] ");
                std::io::stdout().flush().ok();
                let mut answer = String::new();
                std::io::stdin().read_line(&mut answer).ok();
                let answer = answer.trim().to_lowercase();
                if answer != "y" && answer != "yes" {
                    println!("Nothing deleted.");
                    return;
                }
                held = lock(&file_name, true);
                rechecked = Repo::find(&file_name, cli.no_sync, cli.vcs, cli.commit_changes);
                if let Err(e) = lib.load() {
                    eprintln!("Error loading file '{}': {}", file_name, e);
                    std::process::exit(1);
                }
                refuse(broken_links_message(&lib, &file_name));
                let index = find_again(&lib, &target, &[]);
                let mut again = lib.remove_item(index).unwrap();
                again.remove(again.iter().position(|item| *item == target).unwrap());
                if again != removed {
                    eprintln!(
                        "The sub-items of '{target}' were changed meanwhile; nothing was deleted."
                    );
                    std::process::exit(1);
                }
            }

            if let Err(e) = lib.save() {
                eprintln!("Error saving file: {}", e);
                std::process::exit(1);
            }
            println!("Deleted {} item(s) from '{}'", removed.len() + 1, file_name);
            let repo = if asked { rechecked.as_ref() } else { repo };
            if let Some(repo) = repo {
                repo.commit_and_sync(&format!("rtm: delete {}", target.without_links()));
            }
        }
        Commands::Archive { older_than } => {
            let archive = lib.archive_path();
            if let Some(repo) = repo {
                repo.check_archive(&archive, cli.commit_changes);
                repo.sync();
            }
            if let Err(e) = lib.load() {
                eprintln!("Error loading file '{}': {}", file_name, e);
                std::process::exit(1);
            }
            refuse(broken_links_message(&lib, &file_name));
            let today = Local::now().date_naive();
            let cutoff = older_than.map(|days| {
                today
                    .checked_sub_days(chrono::Days::new(days.into()))
                    .unwrap_or(chrono::NaiveDate::MIN)
            });
            let held = lib.archivable(cutoff).held.len();
            let print_held = || {
                if held > 0 {
                    println!(
                        "{held} done item(s) stay in '{file_name}': an item moves only with its \
                         whole tree"
                    );
                }
            };
            let archived = lib.archive(cutoff).unwrap_or_else(|e| {
                eprintln!("Error writing archive '{}': {}", archive.display(), e);
                std::process::exit(1);
            });
            if archived.is_empty() {
                println!("No items to archive in '{}'", file_name);
                print_held();
                return;
            }
            if let Err(e) = lib.save() {
                eprintln!("Error saving file: {}", e);
                std::process::exit(1);
            }
            println!(
                "Archived {} item(s) from '{}' to '{}':",
                archived.len(),
                file_name,
                archive.display()
            );
            for item in &archived {
                println!("  {}", item);
            }
            print_held();
            if let Some(repo) = repo {
                // Checked now that the archive exists: the first archive creates it.
                if repo.vcs.state(&archive).is_ok_and(|s| s == State::Ignored) {
                    eprintln!(
                        "'{}' is ignored by {:?}; the archived items are not synced",
                        archive.display(),
                        repo.vcs
                    );
                }
                let message = match archived.as_slice() {
                    [one] => format!("rtm: archive {}", one.description),
                    many => format!("rtm: archive {} items", many.len()),
                };
                repo.commit_files_and_sync(&[Path::new(&file_name), &archive], &message);
            }
        }
        Commands::FixUuids => {
            if let Some(repo) = repo {
                repo.sync();
            }
            if let Err(e) = lib.load() {
                eprintln!("Error loading file '{}': {}", file_name, e);
                std::process::exit(1);
            }
            let changed = lib.remove_repeated_uuids();
            if changed.is_empty() {
                println!("No repeated uuids in '{}'", file_name);
                return;
            }
            if let Err(e) = lib.save() {
                eprintln!("Error saving file: {}", e);
                std::process::exit(1);
            }
            println!(
                "Removed the uuid from {} item(s) in '{}':",
                changed.len(),
                file_name
            );
            for &i in &changed {
                println!("  {}", lib.list_items()[i]);
            }
            if let Some(repo) = repo {
                repo.commit_and_sync("rtm: remove repeated uuids");
            }
        }
        Commands::FixCycles => {
            if let Some(repo) = repo {
                repo.sync();
            }
            if let Err(e) = lib.load() {
                eprintln!("Error loading file '{}': {}", file_name, e);
                std::process::exit(1);
            }
            // Only the uuids: the refusal of the other writes would refuse the file to be fixed.
            refuse(repeated_uuids_message(&lib, &file_name));
            let changed = lib.remove_link_cycles();
            if changed.is_empty() {
                println!("No link cycles in '{}'", file_name);
                return;
            }
            if let Err(e) = lib.save() {
                eprintln!("Error saving file: {}", e);
                std::process::exit(1);
            }
            println!(
                "Removed the sub: tag from {} item(s) in '{}':",
                changed.len(),
                file_name
            );
            print!("{}", indented(&lib, &changed));
            if let Some(repo) = repo {
                repo.commit_and_sync("rtm: remove link cycles");
            }
        }
        Commands::FixParents => {
            if let Some(repo) = repo {
                repo.sync();
            }
            if let Err(e) = lib.load() {
                eprintln!("Error loading file '{}': {}", file_name, e);
                std::process::exit(1);
            }
            // Only the two problems before it: the refusal of the other writes would refuse the
            // file to be fixed.
            refuse(
                repeated_uuids_message(&lib, &file_name)
                    .or_else(|| link_cycles_message(&lib, &file_name)),
            );
            let changed = lib.remove_missing_parents();
            if changed.is_empty() {
                println!("No missing parents in '{}'", file_name);
                return;
            }
            if let Err(e) = lib.save() {
                eprintln!("Error saving file: {}", e);
                std::process::exit(1);
            }
            println!(
                "Removed the sub: tag from {} item(s) in '{}':",
                changed.len(),
                file_name
            );
            print!("{}", indented(&lib, &changed));
            if let Some(repo) = repo {
                repo.commit_and_sync("rtm: remove missing parents");
            }
        }
        Commands::Sync => match repo {
            Some(repo) if !repo.remote => println!("'{}' has no remote to sync with", file_name),
            Some(repo) => {
                // The pull and push are this command's whole job, so failing them is an error.
                if !repo.sync() {
                    std::process::exit(1);
                }
                println!("Synced '{}'", file_name);
            }
            None => println!(
                "'{}' is not synced (not in a repository, not tracked, or sync is off)",
                file_name
            ),
        },
        Commands::CheckUpdate { .. } | Commands::Mcp => {
            unreachable!("handled before the file is resolved")
        }
    }
    // Held until the command is done, its commit and push included.
    drop(held);
}
