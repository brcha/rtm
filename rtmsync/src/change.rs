use std::borrow::Cow;
use std::fmt::{self, Display};
use std::path::{Path, PathBuf};

use todotxt::TodoItem;

/// What a commit changed. Its `Display` is the commit message, so every frontend words a change
/// alike.
#[derive(Clone, Debug)]
pub enum Change {
    Add(TodoItem),
    Complete(TodoItem),
    /// Several trees at once: the items completed in all.
    CompleteItems(usize),
    Uncomplete(TodoItem),
    /// The item as it was before the edit.
    Edit(TodoItem),
    Delete(TodoItem),
    /// Under another item or to the top level.
    Move(TodoItem),
    /// Between files: `from` is the other file's name as the frontend shows it.
    MoveFrom {
        item: TodoItem,
        from: String,
    },
    MoveTo {
        item: TodoItem,
        to: String,
    },
    /// One item is named by its description, several are counted.
    Archive(Vec<TodoItem>),
    RemoveRepeatedUuids,
    RemoveLinkCycles,
    RemoveMissingParents,
    OutsideChanges,
    Track(PathBuf),
    /// A todo file leaves the repository.
    Remove(PathBuf),
}

/// The item's line, without the tags that link it to other items.
fn line(item: &TodoItem) -> TodoItem {
    item.without_links()
}

fn name(file: &Path) -> Cow<'_, str> {
    file.file_name().unwrap_or_default().to_string_lossy()
}

impl Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Change::Add(item) => write!(f, "rtm: add {}", line(item)),
            Change::Complete(item) => write!(f, "rtm: complete {}", line(item)),
            Change::CompleteItems(count) => write!(f, "rtm: complete {count} items"),
            Change::Uncomplete(item) => write!(f, "rtm: uncomplete {}", line(item)),
            Change::Edit(item) => write!(f, "rtm: edit {}", line(item)),
            Change::Delete(item) => write!(f, "rtm: delete {}", line(item)),
            Change::Move(item) => write!(f, "rtm: move {}", line(item)),
            Change::MoveFrom { item, from } => write!(f, "rtm: move {} from {from}", line(item)),
            Change::MoveTo { item, to } => write!(f, "rtm: move {} to {to}", line(item)),
            Change::Archive(items) => match items.as_slice() {
                [one] => write!(f, "rtm: archive {}", one.description),
                many => write!(f, "rtm: archive {} items", many.len()),
            },
            Change::RemoveRepeatedUuids => f.write_str("rtm: remove repeated uuids"),
            Change::RemoveLinkCycles => f.write_str("rtm: remove link cycles"),
            Change::RemoveMissingParents => f.write_str("rtm: remove missing parents"),
            Change::OutsideChanges => f.write_str("rtm: commit outside changes"),
            Change::Track(file) => write!(f, "rtm: track {}", name(file)),
            Change::Remove(file) => write!(f, "rtm: remove {}", name(file)),
        }
    }
}

#[cfg(test)]
#[path = "tests/change_wording_tests.rs"]
mod wording_tests;
