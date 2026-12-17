use chrono::{Days, NaiveDate};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ErrorData, ServerHandler, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use todotxt::DateFilter;

use crate::tools::{self, Filter, Status};
use crate::{Source, Sources};

/// What the assistant is told about the server.
const INSTRUCTIONS: &str = "Reads and changes the user's todo.txt files (todo.txt format: \
    priority (A), +project, @context, due:YYYY-MM-DD, rec:1w for recurrence). Only the files \
    listed by list_files can be used; the first is the default. Items are numbered by their place \
    in the file; to change one, pass its number and its line exactly as list_items showed them. \
    An item whose sub: tag is another item's uuid: is a sub-item of that item. rtm writes both \
    tags: never type them in a new item, and an edit cannot change them. Add a sub-item with \
    add_item's parent; move an item under another item or to the top level with move_item. \
    Every change is saved at once, and committed and synced when its file syncs (list_files \
    shows which do).";

/// What the assistant is told by a second rtm server of the same client.
const INACTIVE: &str = "Another rtm server is already running for this client; use that one. \
    This one offers no tools.";

#[derive(Clone)]
pub(crate) struct Server {
    sources: Sources,
    /// False for a second rtm server of the same client: it offers no tools.
    active: bool,
    router: ToolRouter<Server>,
}

impl Server {
    pub(crate) fn new(sources: Sources, active: bool) -> Self {
        let router = if active {
            Self::tool_router()
        } else {
            ToolRouter::new()
        };
        Server {
            sources,
            active,
            router,
        }
    }

    /// Runs `work` on the allowed file `file` (the default when none) on a blocking thread, as it
    /// reads files and runs git.
    async fn on_file(
        &self,
        file: Option<String>,
        work: impl FnOnce(&Source) -> Result<String, String> + Send + 'static,
    ) -> Result<CallToolResult, ErrorData> {
        let sources = self.sources.clone();
        let outcome = tokio::task::spawn_blocking(move || {
            let source = tools::pick(sources()?, file.as_deref())?;
            work(&source)
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
        Ok(match outcome {
            Ok(result) => text(result),
            Err(e) => failure(e),
        })
    }

    /// The allowed files, read on a blocking thread (a frontend may read its configuration).
    async fn sources(&self) -> Result<Vec<Source>, String> {
        let sources = self.sources.clone();
        tokio::task::spawn_blocking(move || sources())
            .await
            .map_err(|e| e.to_string())?
    }
}

fn text(text: impl Into<String>) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(text)])
}

/// A tool's failure: a result with `isError`, which the assistant reads, not a protocol error.
fn failure(text: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(text)])
}

/// Which file a tool works on.
#[derive(Deserialize, JsonSchema)]
struct FileArg {
    /// The file's name or path, as list_files shows it; the default file when left out.
    file: Option<String>,
}

#[derive(Deserialize, JsonSchema, Default, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum StatusArg {
    /// Items not completed.
    #[default]
    Open,
    /// Completed items.
    Done,
    /// Both.
    All,
}

#[derive(Deserialize, JsonSchema, Default, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum DueArg {
    /// Any item.
    #[default]
    All,
    /// Due date or threshold date (t:) today.
    Today,
    /// Due date or threshold date (t:) within the next 7 days, today included.
    Week,
    /// Due before today.
    Overdue,
    /// Not actionable yet: it has a due or threshold date, and every one it has is after today.
    Future,
}

#[derive(Deserialize, JsonSchema)]
struct ListArgs {
    /// The file's name or path, as list_files shows it; the default file when left out.
    file: Option<String>,
    /// By completion; open items when left out.
    status: Option<StatusArg>,
    /// By due or threshold date; any when left out.
    due: Option<DueArg>,
    /// Only items carrying every one of these projects (with or without the +); a sub-item also
    /// carries those of the items above it.
    projects: Option<Vec<String>>,
    /// Only items carrying every one of these contexts (with or without the @); a sub-item also
    /// carries those of the items above it.
    contexts: Option<Vec<String>>,
    /// Only items whose line contains this text, ignoring case.
    text: Option<String>,
}

/// An item to link another one under.
#[derive(Deserialize, JsonSchema)]
#[schemars(inline)]
struct ParentArg {
    /// The item's number, as list_items showed it.
    number: usize,
    /// The item's line, exactly as list_items showed it after the number.
    text: String,
}

#[derive(Deserialize, JsonSchema)]
struct AddArgs {
    /// The file's name or path, as list_files shows it; the default file when left out.
    file: Option<String>,
    /// The new item as one todo.txt line, for example "(B) Call the bank +money @phone
    /// due:2026-12-01". Today's date is added as its creation date when it has none.
    line: String,
    /// The open item to add the new one under, as its sub-item; a top-level item when left out.
    parent: Option<ParentArg>,
}

#[derive(Deserialize, JsonSchema)]
struct ItemArgs {
    /// The file's name or path, as list_files shows it; the default file when left out.
    file: Option<String>,
    /// The item's number, as list_items showed it.
    number: usize,
    /// The item's line, exactly as list_items showed it after the number.
    text: String,
}

#[derive(Deserialize, JsonSchema)]
struct EditArgs {
    /// The file's name or path, as list_files shows it; the default file when left out.
    file: Option<String>,
    /// The item's number, as list_items showed it.
    number: usize,
    /// The item's line, exactly as list_items showed it after the number.
    text: String,
    /// The whole new todo.txt line for the item (priority, due date, projects and so on all go
    /// through it). Its creation date is kept when the new line has none.
    new_line: String,
}

#[derive(Deserialize, JsonSchema)]
struct MoveArgs {
    /// The file's name or path, as list_files shows it; the default file when left out.
    file: Option<String>,
    /// The item's number, as list_items showed it.
    number: usize,
    /// The item's line, exactly as list_items showed it after the number.
    text: String,
    /// The open item to move it under. Give this or top_level, not both.
    parent: Option<ParentArg>,
    /// True to make it a top-level item. Give this or parent, not both.
    top_level: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
struct ArchiveArgs {
    /// The file's name or path, as list_files shows it; the default file when left out.
    file: Option<String>,
    /// Only items completed more than this many days ago (0: before today). Leave it out, or
    /// give completed_before instead.
    older_than_days: Option<u32>,
    /// Only items completed before this date, as YYYY-MM-DD. Leave it out, or give
    /// older_than_days instead.
    completed_before: Option<String>,
}

/// The date `archive_items` archives items completed before: from at most one of its arguments,
/// none for every done item.
fn archive_cutoff(
    older_than_days: Option<u32>,
    completed_before: Option<&str>,
    today: NaiveDate,
) -> Result<Option<NaiveDate>, String> {
    match (older_than_days, completed_before) {
        (Some(_), Some(_)) => {
            Err("Give older_than_days or completed_before, not both. Nothing was changed.".into())
        }
        (Some(days), None) => Ok(Some(
            today
                .checked_sub_days(Days::new(days.into()))
                .unwrap_or(NaiveDate::MIN),
        )),
        (None, Some(date)) => NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d")
            .map(Some)
            .map_err(|_| {
                format!("'{date}' is not a date in YYYY-MM-DD form. Nothing was changed.")
            }),
        (None, None) => Ok(None),
    }
}

/// The item `move_item` moves under: `None` for the top level. Exactly one of the arguments is
/// given; `top_level: false` counts as not given, and a missing `parent` never means the top level.
fn move_target(
    parent: Option<ParentArg>,
    top_level: Option<bool>,
) -> Result<Option<ParentArg>, String> {
    match (parent, top_level == Some(true)) {
        (Some(_), true) => Err("Give parent or top_level, not both. Nothing was changed.".into()),
        (None, false) => Err(
            "Give parent, the item to move it under, or top_level: true. Nothing was changed."
                .into(),
        ),
        (parent, _) => Ok(parent),
    }
}

#[tool_router]
impl Server {
    #[tool(
        description = "Lists the todo.txt files this server can use, one per line: the name to \
            pass as `file` to the other tools, its path, and whether changes are synced through \
            its repository. The first is the default.",
        annotations(read_only_hint = true)
    )]
    async fn list_files(&self) -> Result<CallToolResult, ErrorData> {
        Ok(match self.sources().await {
            Ok(sources) if sources.is_empty() => failure("No todo.txt files are configured."),
            Ok(sources) => text(
                sources
                    .iter()
                    .enumerate()
                    .map(|(i, source)| {
                        format!(
                            "{}: {} ({}{})",
                            source.name(),
                            source.path.display(),
                            if source.sync { "synced" } else { "not synced" },
                            if i == 0 { ", default" } else { "" }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            Err(e) => failure(e),
        })
    }

    #[tool(
        description = "Lists the items of a todo.txt file, one per line: the item's number and \
            its todo.txt line. Open items by default; filter by status, due or threshold date, \
            projects, contexts and text. A sub-item (a line whose sub: tag is another line's \
            uuid:) also matches the projects and contexts of the items above it, which its own \
            line does not show.",
        annotations(read_only_hint = true)
    )]
    async fn list_items(
        &self,
        Parameters(args): Parameters<ListArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let filter = Filter {
            status: match args.status.unwrap_or_default() {
                StatusArg::Open => Status::Open,
                StatusArg::Done => Status::Done,
                StatusArg::All => Status::All,
            },
            due: match args.due.unwrap_or_default() {
                DueArg::All => DateFilter::All,
                DueArg::Today => DateFilter::Today,
                DueArg::Week => DateFilter::Week,
                DueArg::Overdue => DateFilter::Overdue,
                DueArg::Future => DateFilter::Future,
            },
            projects: args.projects.unwrap_or_default(),
            contexts: args.contexts.unwrap_or_default(),
            text: args.text,
        };
        self.on_file(args.file, move |source| tools::list_items(source, &filter))
            .await
    }

    #[tool(
        description = "Lists every +project and @context in a todo.txt file, with how many open \
            items carry each; a sub-item also counts under the projects and contexts of the \
            items above it.",
        annotations(read_only_hint = true)
    )]
    async fn list_projects_and_contexts(
        &self,
        Parameters(args): Parameters<FileArg>,
    ) -> Result<CallToolResult, ErrorData> {
        self.on_file(args.file, tools::list_projects_and_contexts)
            .await
    }

    #[tool(
        description = "Adds an item, given as one todo.txt line, at the top level or, with \
            `parent`, as a sub-item of that open item. Returns its number and line and, with \
            `parent`, the parent's line: the first sub-item gives the parent a uuid: tag, so name \
            the parent by the returned line from then on.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn add_item(
        &self,
        Parameters(args): Parameters<AddArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.on_file(args.file, move |source| match &args.parent {
            Some(parent) => tools::add_sub_item(source, parent.number, &parent.text, &args.line),
            None => tools::add_item(source, &args.line),
        })
        .await
    }

    #[tool(
        description = "Marks an item done, with today's completion date. Every open sub-item \
            below it is completed too, and the result lists each item completed. A recurring item \
            (rec:) gets its next occurrence added, which the result shows.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn complete_item(
        &self,
        Parameters(args): Parameters<ItemArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.on_file(args.file, move |source| {
            tools::complete_item(source, args.number, &args.text)
        })
        .await
    }

    #[tool(
        description = "Marks a completed item open again. The completed parents of a sub-item \
            are reopened with it, and the result lists them; the item's own sub-items stay as they \
            are.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn uncomplete_item(
        &self,
        Parameters(args): Parameters<ItemArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.on_file(args.file, move |source| {
            tools::uncomplete_item(source, args.number, &args.text)
        })
        .await
    }

    #[tool(
        description = "Replaces an item's line with a new todo.txt line: for its text, priority, \
            due date, projects, contexts or recurrence. An edit cannot change the item's uuid: \
            and sub: tags, and keeps them when the new line leaves them out: to move the item \
            under another item or to the top level, use move_item.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn edit_item(
        &self,
        Parameters(args): Parameters<EditArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.on_file(args.file, move |source| {
            tools::edit_item(source, args.number, &args.text, &args.new_line)
        })
        .await
    }

    #[tool(
        description = "Moves an open item, with its sub-items, under another open item \
            (`parent`) or to the top level (`top_level: true`); give exactly one of the two. The \
            item keeps its number and its place in the file: only its sub: tag changes, and a \
            parent without a uuid: tag gets one. Returns the item's line and the parent's as they \
            now read; name both by the returned lines from then on. A completed item is not \
            moved, and nothing moves under a completed item, under itself or under one of its own \
            sub-items.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn move_item(
        &self,
        Parameters(args): Parameters<MoveArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let parent = match move_target(args.parent, args.top_level) {
            Ok(parent) => parent,
            Err(e) => return Ok(failure(e)),
        };
        self.on_file(args.file, move |source| {
            let parent = parent.as_ref().map(|p| (p.number, p.text.as_str()));
            tools::move_item(source, args.number, &args.text, parent)
        })
        .await
    }

    #[tool(
        description = "Moves completed items to the file's archive: done.txt next to todo.txt, \
            <name>.done.<ext> next to any other file. Open items never move, and nothing is lost: \
            the items stay in the archive. An item and its sub-items move only together, once \
            every item of the tree is completed (and old enough, with an age); until then its \
            completed items stay in the file, and the result says how many did. Give \
            older_than_days or completed_before, at most one, to keep recently completed items; a \
            completed item without a completion date counts as old. Returns the archive and the \
            moved lines.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn archive_items(
        &self,
        Parameters(args): Parameters<ArchiveArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let today = chrono::Local::now().date_naive();
        let cutoff = match archive_cutoff(
            args.older_than_days,
            args.completed_before.as_deref(),
            today,
        ) {
            Ok(cutoff) => cutoff,
            Err(e) => return Ok(failure(e)),
        };
        self.on_file(args.file, move |source| {
            tools::archive_items(source, cutoff)
        })
        .await
    }

    #[tool(
        description = "Deletes an item and its sub-items. Returns every line it removed. Ask the \
            user before deleting; completing an item is usually what they want.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn delete_item(
        &self,
        Parameters(args): Parameters<ItemArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.on_file(args.file, move |source| {
            tools::delete_item(source, args.number, &args.text)
        })
        .await
    }
}

#[tool_handler(router = self.router)]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("rtm", env!("CARGO_PKG_VERSION")))
            .with_instructions(if self.active { INSTRUCTIONS } else { INACTIVE })
    }
}

#[cfg(test)]
#[path = "tests/server_duplicate_tests.rs"]
mod duplicate_tests;

#[cfg(test)]
#[path = "tests/server_archive_tests.rs"]
mod archive_tests;

#[cfg(test)]
#[path = "tests/server_move_tests.rs"]
mod move_tests;
