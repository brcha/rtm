//! What the tools do, synchronously, on one of the allowed files. `Ok` is the text the client
//! reads; `Err` is a failure (shown with `isError`), and a write that fails changes nothing.
//!
//! Every call loads the file from disk; nothing is kept between calls, since other clients, rtmapp
//! and rtmcli may change it meanwhile. Items are numbered by their position in the file, from 1,
//! and a change names its item by that number and its line as listed: when the line at the number
//! differs (the file changed), the one item with that line is used, else nothing changes.

use std::path::Path;

use chrono::{Local, NaiveDate};
use todotxt::{
    DateFilter, SetParentError, TodoContext, TodoItem, TodoLibrary, TodoProject, WriteLock,
};

use crate::Source;
use crate::sync::RepoWrite;

/// Which items `list_items` shows by completion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Status {
    #[default]
    Open,
    Done,
    All,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Filter {
    pub(crate) status: Status,
    pub(crate) due: DateFilter,
    pub(crate) projects: Vec<String>,
    pub(crate) contexts: Vec<String>,
    pub(crate) text: Option<String>,
}

/// The allowed file the client asked for by name or path, else the first.
pub(crate) fn pick(sources: Vec<Source>, file: Option<&str>) -> Result<Source, String> {
    let names = || {
        sources
            .iter()
            .map(Source::name)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let Some(file) = file else {
        return sources
            .first()
            .cloned()
            .ok_or_else(|| "No todo.txt files are configured.".to_owned());
    };
    sources
        .iter()
        .find(|source| source.name() == file || source.path.to_string_lossy() == file)
        .cloned()
        .ok_or_else(|| {
            format!(
                "'{file}' is not one of the files this server can use: {}.",
                names()
            )
        })
}

pub(crate) fn list_items(source: &Source, filter: &Filter) -> Result<String, String> {
    let lib = load(source)?;
    let projects = tags::<TodoProject>(&filter.projects, '+')?;
    let contexts = tags::<TodoContext>(&filter.contexts, '@')?;
    let today = Local::now().date_naive();
    let text = filter.text.as_deref().map(str::to_lowercase);
    let lines: Vec<String> = lib
        .filter_items(&projects, &contexts)
        .into_iter()
        .filter_map(|i| {
            let item = &lib.items[i];
            let line = item.to_string();
            let shown = match filter.status {
                Status::Open => !item.done,
                Status::Done => item.done,
                Status::All => true,
            } && filter.due.matches(item, today)
                && text
                    .as_deref()
                    .is_none_or(|text| line.to_lowercase().contains(text));
            shown.then(|| numbered(i, &line))
        })
        .collect();
    let result = if lines.is_empty() {
        "No matching items.".to_owned()
    } else {
        lines.join("\n")
    };
    Ok(with_broken_links(&lib, result))
}

pub(crate) fn list_projects_and_contexts(source: &Source) -> Result<String, String> {
    let lib = load(source)?;
    let mut lines: Vec<String> = lib
        .projects()
        .into_iter()
        .map(|(project, open)| format!("{project} ({open} open)"))
        .collect();
    lines.extend(
        lib.contexts()
            .into_iter()
            .map(|(context, open)| format!("{context} ({open} open)")),
    );
    let result = if lines.is_empty() {
        "No projects or contexts.".to_owned()
    } else {
        lines.join("\n")
    };
    Ok(with_broken_links(&lib, result))
}

pub(crate) fn add_item(source: &Source, line: &str) -> Result<String, String> {
    let item = parse(line)?;
    item.check_links(None)
        .map_err(|e| cannot_be_saved(line, e))?;
    write(source, true, None, |lib| {
        let message = format!("rtm: add {}", item.description);
        lib.add_item(item);
        let i = lib.items.len() - 1;
        Ok((
            Some(message),
            format!("Added {}", numbered(i, &lib.items[i])),
        ))
    })
}

/// Adds `line` as a sub-item of the item numbered `number` that reads `text`. The result shows the
/// parent's line too: its first sub-item gives it a `uuid:`, so the line listed before is outdated.
pub(crate) fn add_sub_item(
    source: &Source,
    number: usize,
    text: &str,
    line: &str,
) -> Result<String, String> {
    let item = parse(line)?;
    item.check_links(None)
        .map_err(|e| cannot_be_saved(line, e))?;
    write(source, false, None, |lib| {
        let parent = find(lib, number, text)?;
        let message = format!("rtm: add {}", item.description);
        lib.add_sub_item(parent, item, None)
            .map_err(|e| format!("Item {} cannot be the parent: {e}.", parent + 1))?;
        let i = lib.items.len() - 1;
        Ok((
            Some(message),
            format!(
                "Added {}\nParent: {}",
                numbered(i, &lib.items[i]),
                numbered(parent, &lib.items[parent])
            ),
        ))
    })
}

pub(crate) fn complete_item(source: &Source, number: usize, text: &str) -> Result<String, String> {
    write(source, false, None, |lib| {
        let i = find(lib, number, text)?;
        if lib.items[i].done {
            return Err(format!("Item {} is already completed.", i + 1));
        }
        let message = format!("rtm: complete {}", lib.items[i].without_links());
        let completion = lib.complete_item(i).unwrap_or_default();
        let mut result = match completion.completed.as_slice() {
            [_] => format!("Completed {}", numbered(i, &lib.items[i])),
            several => format!(
                "Completed {} items (the item and its open sub-items):{}",
                several.len(),
                numbered_lines(lib, several)
            ),
        };
        for next in completion.next {
            result.push_str(&format!("\nNext: {}", numbered(next, &lib.items[next])));
        }
        Ok((Some(message), result))
    })
}

pub(crate) fn uncomplete_item(
    source: &Source,
    number: usize,
    text: &str,
) -> Result<String, String> {
    write(source, false, None, |lib| {
        let i = find(lib, number, text)?;
        if !lib.items[i].done {
            return Err(format!("Item {} is not completed.", i + 1));
        }
        let message = format!("rtm: uncomplete {}", lib.items[i].without_links());
        let result = match lib.uncomplete_item(i).unwrap_or_default().as_slice() {
            [_] => format!("Reopened {}", numbered(i, &lib.items[i])),
            several => format!(
                "Reopened {} items (the item and the completed items above it):{}",
                several.len(),
                numbered_lines(lib, several)
            ),
        };
        Ok((Some(message), result))
    })
}

pub(crate) fn edit_item(
    source: &Source,
    number: usize,
    text: &str,
    new_line: &str,
) -> Result<String, String> {
    let mut new = parse(new_line)?;
    write(source, false, None, |lib| {
        let i = find(lib, number, text)?;
        let old = &lib.items[i];
        new.check_links(Some(old))
            .map_err(|e| cannot_be_saved(new_line, e))?;
        // Facts the new line leaves out are kept rather than lost: the creation date, and the
        // links that make an item a sub-item.
        new.creation_date = new.creation_date.or(old.creation_date);
        new.uuid = new.uuid.or(old.uuid);
        new.sub = new.sub.or(old.sub);
        let message = format!("rtm: edit {}", old.without_links());
        lib.replace_item(i, new);
        Ok((
            Some(message),
            format!("Changed {}", numbered(i, &lib.items[i])),
        ))
    })
}

/// Moves the item numbered `number` that reads `text`, with its sub-items, under `parent` (its
/// number and line), or to the top level for `None`. The result shows the item's line and the
/// parent's: a parent without a `uuid:` gets one, so the line listed before is outdated. Moving an
/// item to where it already is changes nothing and is refused.
pub(crate) fn move_item(
    source: &Source,
    number: usize,
    text: &str,
    parent: Option<(usize, &str)>,
) -> Result<String, String> {
    write(source, false, None, |lib| {
        let i = find(lib, number, text)?;
        let parent = parent
            .map(|(number, text)| find(lib, number, text))
            .transpose()?;
        let kept = lib.items[i].sub;
        let message = format!("rtm: move {}", lib.items[i].without_links());
        let sub = lib
            .set_parent(i, parent, None)
            .map_err(|e| match (e, parent) {
                (SetParentError::Parent(e), Some(parent)) => {
                    format!("Item {} cannot be the parent: {e}.", parent + 1)
                }
                (e, _) => format!("Item {} cannot be moved: {e}.", i + 1),
            })?;
        if sub == kept {
            return Err(match parent {
                Some(parent) => format!(
                    "Item {} is already a sub-item of item {}.",
                    i + 1,
                    parent + 1
                ),
                None => format!("Item {} is already a top-level item.", i + 1),
            });
        }
        let result = match parent {
            Some(parent) => format!(
                "Moved {}\nParent: {}",
                numbered(i, &lib.items[i]),
                numbered(parent, &lib.items[parent])
            ),
            None => format!(
                "Moved {}\nIt is now a top-level item.",
                numbered(i, &lib.items[i])
            ),
        };
        Ok((Some(message), result))
    })
}

pub(crate) fn delete_item(source: &Source, number: usize, text: &str) -> Result<String, String> {
    write(source, false, None, |lib| {
        let i = find(lib, number, text)?;
        let message = format!("rtm: delete {}", lib.items[i].without_links());
        let removed = lib.remove_item(i).unwrap_or_default();
        let lines: Vec<String> = removed.iter().map(TodoItem::to_string).collect();
        let result = if lines.len() == 1 {
            format!("Deleted: {}", lines[0])
        } else {
            format!(
                "Deleted {} items (the item and its sub-items):\n{}",
                lines.len(),
                lines.join("\n")
            )
        };
        Ok((Some(message), result))
    })
}

/// Moves the item trees completed before `cutoff` (every done tree without one; an undated done
/// item counts as old) to the file's archive, committed together with the file. The result counts
/// the done items that stay with their tree.
pub(crate) fn archive_items(source: &Source, cutoff: Option<NaiveDate>) -> Result<String, String> {
    let archive = TodoLibrary::new(source.path.to_string_lossy().into_owned()).archive_path();
    write(source, false, Some(&archive), |lib| {
        let held = lib.archivable(cutoff).held.len();
        let counted = |result: String| match held {
            0 => result,
            _ => format!(
                "{result}\n{held} completed item(s) stay in '{}': an item and its sub-items move \
                 only together, once every item of the tree is completed and old enough.",
                source.path.display()
            ),
        };
        // shortcut: a failed append (a full disk) may leave part of the lines in the archive,
        // which "Nothing was changed." does not mention (the todo file keeps them all); word the
        // refusal apart if it is ever seen.
        let archived = lib
            .archive(cutoff)
            .map_err(|e| format!("Cannot write '{}': {e}.", archive.display()))?;
        let message = match archived.as_slice() {
            [] => {
                let none = format!("No items to archive in '{}'.", source.path.display());
                return Ok((None, counted(none)));
            }
            [one] => format!("rtm: archive {}", one.description),
            many => format!("rtm: archive {} items", many.len()),
        };
        let lines: Vec<String> = archived.iter().map(TodoItem::to_string).collect();
        let result = format!(
            "Archived {} item(s) to '{}':\n{}",
            archived.len(),
            archive.display(),
            lines.join("\n")
        );
        Ok((Some(message), counted(result)))
    })
}

/// One change: holds the write lock (on the file's repository, `rtmsync::lock_target`) from before
/// the repository check (another rtm process between its save and its commit would look like an
/// outside change) until after the push; pulls, loads, applies `change`, saves, commits and pushes.
/// `change` returns the commit message and the result, or a refusal; no message means it changed
/// nothing, so nothing is saved or committed. With `may_create`, a missing file starts empty. An
/// `archive` the change writes too is checked for outside changes first and committed with the
/// file.
fn write(
    source: &Source,
    may_create: bool,
    archive: Option<&Path>,
    change: impl FnOnce(&mut TodoLibrary) -> Result<(Option<String>, String), String>,
) -> Result<String, String> {
    // Everything up to the save refuses the change and leaves the file as it was.
    let refused = |e: String| format!("{e} Nothing was changed.");
    // Before the lock and the pull, which a symlink would lead to the target's repository.
    todotxt::refuse_symlink(&source.path).map_err(|e| refused(format!("{e}.")))?;
    // The repository's, not only the file's: a pull rewrites every file of the repository.
    let target = rtmsync::lock_target(&source.path);
    let _lock = WriteLock::acquire(&target)
        .map_err(|e| refused(format!("Cannot lock '{}': {e}.", target.display())))?;
    let mut repo = RepoWrite::find(source).map_err(refused)?;
    if let Some(archive) = archive {
        repo.check_archive(archive).map_err(refused)?;
    }
    repo.pull().map_err(refused)?;
    let mut lib = if may_create && !source.path.exists() {
        TodoLibrary::new(source.path.to_string_lossy().into_owned())
    } else {
        load(source).map_err(refused)?
    };
    if let Some(message) = broken_links_message(&lib) {
        return Err(refused(message));
    }
    let (message, result) = change(&mut lib).map_err(refused)?;
    let Some(message) = message else {
        return Ok(std::iter::once(result)
            .chain(repo.notes)
            .collect::<Vec<_>>()
            .join("\n"));
    };
    lib.save()
        .map_err(|e| format!("Cannot write '{}': {e}", source.path.display()))?;
    if let Some(archive) = archive {
        repo.note_if_ignored(archive);
    }
    repo.commit_and_push(archive.as_slice(), &message);
    Ok(std::iter::once(result)
        .chain(repo.notes)
        .collect::<Vec<_>>()
        .join("\n"))
}

fn load(source: &Source) -> Result<TodoLibrary, String> {
    todotxt::refuse_symlink(&source.path).map_err(|e| format!("{e}."))?;
    let mut lib = TodoLibrary::new(source.path.to_string_lossy().into_owned());
    lib.load()
        .map_err(|e| format!("Cannot read '{}': {e}.", source.path.display()))?;
    Ok(lib)
}

/// What to tell the client about items sharing a uuid, or `None` when every uuid is unique.
fn repeated_uuids_message(lib: &TodoLibrary) -> Option<String> {
    let groups: Vec<String> = lib
        .repeated_uuids()
        .iter()
        .map(|group| {
            let numbers: Vec<String> = group.iter().map(|i| (i + 1).to_string()).collect();
            let (last, rest) = numbers
                .split_last()
                .expect("a repeated uuid has two or more items");
            let lines: Vec<String> = group.iter().map(|&i| numbered(i, &lib.items[i])).collect();
            format!(
                "Items {} and {last} share a uuid, so their sub-items cannot be told apart:\n{}\n\
                 No change is possible until the user has fixed this. Ask them to run \
                 'rtmcli fix-uuids' on this\nfile, or to use Fix uuids in rtmapp.",
                rest.join(", "),
                lines.join("\n")
            )
        })
        .collect();
    (!groups.is_empty()).then(|| groups.join("\n"))
}

/// What to tell the client about `sub:` link cycles, or `None` when there is none.
fn link_cycles_message(lib: &TodoLibrary) -> Option<String> {
    let groups: Vec<String> = lib
        .link_cycles()
        .iter()
        .map(|group| {
            format!(
                "A sub: link cycle runs through:{}\n\
                 No change is possible until the user has fixed this. Ask them to run \
                 'rtmcli fix-cycles' on this\nfile, or to use Fix cycles in rtmapp.",
                numbered_lines(lib, group)
            )
        })
        .collect();
    (!groups.is_empty()).then(|| groups.join("\n"))
}

/// What to tell the client about `sub:` tags that name no item, or `None` when there is none.
fn missing_parents_message(lib: &TodoLibrary) -> Option<String> {
    let missing = lib.missing_parents();
    (!missing.is_empty()).then(|| {
        format!(
            "sub: names a parent that is not in the file, on:{}\n\
             No change is possible until the user has fixed this. Ask them to run \
             'rtmcli fix-parents' on this\nfile, or to use Fix parents in rtmapp.",
            numbered_lines(lib, &missing)
        )
    })
}

/// Why `lib` takes no change. Repeated uuids come before link cycles, and those before missing
/// parents: one problem at a time.
fn broken_links_message(lib: &TodoLibrary) -> Option<String> {
    repeated_uuids_message(lib)
        .or_else(|| link_cycles_message(lib))
        .or_else(|| missing_parents_message(lib))
}

/// `result`, followed by what blocks changes to `lib`, if anything does.
fn with_broken_links(lib: &TodoLibrary, result: String) -> String {
    match broken_links_message(lib) {
        Some(message) => format!("{result}\n\n{message}"),
        None => result,
    }
}

fn parse(line: &str) -> Result<TodoItem, String> {
    let line = line.trim();
    if line.is_empty() || TodoItem::check_one_line(line).is_err() {
        return Err("Give exactly one todo.txt line.".to_owned());
    }
    let item: TodoItem = line
        .parse()
        .map_err(|e| format!("'{line}' is not a valid todo.txt line: {e}."))?;
    item.check_dates().map_err(|e| cannot_be_saved(line, e))?;
    Ok(item)
}

fn cannot_be_saved(line: &str, e: impl std::fmt::Display) -> String {
    format!("'{}' cannot be saved: {e}.", line.trim())
}

/// The tags `names` (with or without the leading `sigil`).
fn tags<T: std::str::FromStr>(names: &[String], sigil: char) -> Result<Vec<T>, String> {
    names
        .iter()
        .map(|name| {
            let tag = format!("{sigil}{}", name.trim_start_matches(sigil));
            tag.parse()
                .map_err(|_| format!("'{name}' is not a valid tag."))
        })
        .collect()
}

/// The index of the item numbered `number` whose line is `text`; see the module comment. An item
/// that only gained its `uuid:` since `text` was listed (its first sub-item gives it one) is never
/// taken for it, nor is an identical line elsewhere in its place: the refusal shows the new line.
fn find(lib: &TodoLibrary, number: usize, text: &str) -> Result<usize, String> {
    let text = text.trim();
    let items = &lib.items;
    if let Some(i) = number.checked_sub(1)
        && items.get(i).is_some_and(|item| item.to_string() == text)
    {
        return Ok(i);
    }
    let given = text.parse::<TodoItem>().ok();
    let same: Vec<usize> = (0..items.len())
        .filter(|&i| items[i].to_string() == text)
        .collect();
    let gained: Vec<usize> = (0..items.len())
        .filter(|&i| {
            items[i].uuid.is_some()
                && given.as_ref().is_some_and(|given| {
                    TodoItem {
                        uuid: None,
                        ..items[i].clone()
                    } == *given
                })
        })
        .collect();
    if let ([i], []) = (&same[..], &gained[..]) {
        return Ok(*i);
    }
    let mut error = match (same.len(), gained.is_empty()) {
        (0, _) => format!("No item reads '{text}' any more; list the items again."),
        (_, false) => format!("Item {number} no longer reads '{text}'; list the items again."),
        _ => format!("Several items read '{text}'; list the items again and use the number shown."),
    };
    let now = if gained.is_empty() {
        let uuid = given.as_ref().and_then(|given| given.uuid);
        uuid.filter(|_| same.is_empty())
            .and_then(|uuid| items.iter().position(|item| item.uuid == Some(uuid)))
    } else if let [only] = gained[..] {
        Some(only)
    } else {
        number.checked_sub(1).filter(|i| gained.contains(i))
    };
    if let Some(i) = now {
        error.push_str(&format!(" It now reads: {}", numbered(i, &items[i])));
    }
    Err(error)
}

/// An item as listed: its number, from 1, and its line.
fn numbered(index: usize, item: impl std::fmt::Display) -> String {
    format!("{} {item}", index + 1)
}

/// The items at `indices`, numbered, each after a line break.
fn numbered_lines(lib: &TodoLibrary, indices: &[usize]) -> String {
    indices
        .iter()
        .map(|&i| format!("\n{}", numbered(i, &lib.items[i])))
        .collect()
}

#[cfg(test)]
#[path = "tests/tools_support_tests.rs"]
mod support_tests;

#[cfg(test)]
#[path = "tests/tools_listing_tests.rs"]
mod listing_tests;

#[cfg(test)]
#[path = "tests/tools_changes_tests.rs"]
mod changes_tests;

#[cfg(test)]
#[path = "tests/tools_move_tests.rs"]
mod move_tests;

#[cfg(test)]
#[path = "tests/tools_archive_tests.rs"]
mod archive_tests;

#[cfg(test)]
#[path = "tests/tools_uuids_tests.rs"]
mod uuids_tests;

#[cfg(test)]
#[path = "tests/tools_cycles_tests.rs"]
mod cycles_tests;

#[cfg(test)]
#[path = "tests/tools_missing_parents_tests.rs"]
mod missing_parents_tests;
