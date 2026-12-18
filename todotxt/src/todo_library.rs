use crate::todo_context::TodoContext;
use crate::todo_item::TodoItem;
use crate::todo_project::TodoProject;
use crate::todo_recurrence::TodoRecurrenceUnit;
use chrono::{Datelike, Duration, Local, Months, NaiveDate, Weekday};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq)]
pub struct TodoLibrary {
    pub file_name: String,
    pub items: Vec<TodoItem>,
    final_newline: bool,
}

impl TodoLibrary {
    pub fn new(file_name: String) -> Self {
        TodoLibrary {
            file_name,
            items: Vec::new(),
            final_newline: true,
        }
    }

    pub fn load(&mut self) -> Result<(), std::io::Error> {
        refuse_symlink(Path::new(&self.file_name))?;
        let content = std::fs::read_to_string(&self.file_name)?;
        // `lines` also drops the `\r` of CRLF line endings, so they are saved as LF.
        self.items = content
            .lines()
            .filter_map(|line| line.parse::<TodoItem>().ok())
            .collect();
        self.final_newline = content.is_empty() || content.ends_with('\n');
        Ok(())
    }

    pub fn save(&self) -> Result<(), std::io::Error> {
        let mut content = self
            .items
            .iter()
            .map(|item| item.to_string())
            .collect::<Vec<String>>()
            .join("\n");
        if self.final_newline && !self.items.is_empty() {
            content.push('\n');
        }
        write_atomic(Path::new(&self.file_name), content)
    }

    pub fn add_item(&mut self, mut item: TodoItem) {
        // A done item can carry a creation date only with a completion date, and the date
        // cannot be invented later, so items get one here, where they enter the library.
        if item.creation_date.is_none() {
            item.creation_date = Some(Local::now().date_naive());
        }
        self.items.push(item);
    }

    /// The indices, ascending, of the item at `index` and, recursively, of every item whose
    /// `sub` is the uuid of one of them. `index` must be in bounds.
    pub(crate) fn sub_tree(&self, index: usize) -> Vec<usize> {
        let mut children: HashMap<Uuid, Vec<usize>> = HashMap::new();
        for (i, item) in self.items.iter().enumerate() {
            if let Some(parent) = item.sub {
                children.entry(parent).or_default().push(i);
            }
        }
        let mut tree = BTreeSet::from([index]);
        let mut pending: Vec<Uuid> = self.items[index].uuid.into_iter().collect();
        // Removing an entry expands each uuid once, so cyclic links terminate.
        while let Some(parent) = pending.pop() {
            for i in children.remove(&parent).unwrap_or_default() {
                if tree.insert(i) {
                    pending.extend(self.items[i].uuid);
                }
            }
        }
        tree.into_iter().collect()
    }

    /// For every item, the index of its parent: the first item whose `uuid` is its `sub`.
    /// `None` without one, and for every item on a link cycle, so a walk up always ends.
    pub(crate) fn parents(&self) -> Vec<Option<usize>> {
        self.links().parents
    }

    fn links(&self) -> Links {
        let mut first: HashMap<Uuid, usize> = HashMap::new();
        for (i, item) in self.items.iter().enumerate() {
            if let Some(uuid) = item.uuid {
                first.entry(uuid).or_insert(i);
            }
        }
        let mut parents: Vec<Option<usize>> = self
            .items
            .iter()
            .map(|item| item.sub.and_then(|sub| first.get(&sub).copied()))
            .collect();
        let missing = (0..parents.len())
            .filter(|&i| self.items[i].sub.is_some() && parents[i].is_none())
            .collect();
        // The item each walk up started from, so every item is followed once.
        let mut walk = vec![None; parents.len()];
        let mut cycles = Vec::new();
        for start in 0..parents.len() {
            let mut next = Some(start);
            while let Some(i) = next
                && walk[i].is_none()
            {
                walk[i] = Some(start);
                next = parents[i];
            }
            // Arriving at an item of this same walk closes a cycle: unlink its members.
            if next.is_some_and(|i| walk[i] == Some(start)) {
                let mut members = Vec::new();
                while let Some(i) = next {
                    next = parents[i].take();
                    // The walk returns to the first member, whose link is already taken.
                    if next.is_some() {
                        members.push(i);
                    }
                }
                members.sort_unstable();
                cycles.push(members);
            }
        }
        // A walk can lead into a later cycle before an earlier one is reached.
        cycles.sort_unstable();
        Links {
            parents,
            cycles,
            missing,
        }
    }

    /// The indices of the items on each `sub:` link cycle, one group per cycle: indices
    /// ascending, groups ordered by their first. An item that is its own parent is a cycle of
    /// one. The parent of an item is the one `parents` finds; items below a cycle are not listed.
    pub fn link_cycles(&self) -> Vec<Vec<usize>> {
        self.links().cycles
    }

    /// Removes the `sub:` of every item `link_cycles` lists and keeps every `uuid:`, so items
    /// linked under them stay there. Returns the changed indices, ascending; does not save.
    pub fn remove_link_cycles(&mut self) -> Vec<usize> {
        let mut changed: Vec<usize> = self.link_cycles().into_iter().flatten().collect();
        changed.sort_unstable();
        for &index in &changed {
            self.items[index].sub = None;
        }
        changed
    }

    /// The indices, ascending, of the items whose `sub:` holds a uuid no item has. An item on a
    /// link cycle has a parent and is not listed.
    pub fn missing_parents(&self) -> Vec<usize> {
        self.links().missing
    }

    /// Removes the `sub:` of every item `missing_parents` lists and keeps every `uuid:`; no
    /// item's parent changes, as those had none. Returns the changed indices, ascending; does
    /// not save.
    pub fn remove_missing_parents(&mut self) -> Vec<usize> {
        let changed = self.missing_parents();
        for &index in &changed {
            self.items[index].sub = None;
        }
        changed
    }

    /// The items at `indices` as a tree: each follows its nearest ancestor among them, one level
    /// deeper, or is at depth 0 without one. Top-level items, and the sub-items of one parent,
    /// keep the order of `indices`, which must hold each index once, all in bounds.
    pub fn tree_order(&self, indices: &[usize]) -> Vec<TreeRow> {
        let parents = self.parents();
        let mut listed = vec![false; self.items.len()];
        for &index in indices {
            listed[index] = true;
        }
        let mut top = Vec::new();
        let mut below = vec![Vec::new(); self.items.len()];
        for &index in indices {
            let mut above = parents[index];
            while let Some(i) = above
                && !listed[i]
            {
                above = parents[i];
            }
            match above {
                Some(i) => below[i].push(index),
                None => top.push(index),
            }
        }
        // A stack, as a hand-edited file can nest deeper than recursion would allow.
        let mut pending: Vec<TreeRow> = top
            .into_iter()
            .rev()
            .map(|index| TreeRow { index, depth: 0 })
            .collect();
        let mut rows = Vec::with_capacity(indices.len());
        while let Some(row) = pending.pop() {
            rows.push(row);
            let depth = row.depth + 1;
            pending.extend(
                below[row.index]
                    .iter()
                    .rev()
                    .map(|&index| TreeRow { index, depth }),
            );
        }
        rows
    }

    /// Appends `item` as a sub-item of the item at `parent` and returns the parent's uuid. A
    /// parent without one receives `uuid`, or a random one for `None`; otherwise `uuid` is
    /// ignored. To redo the call on the file read again, pass the uuid the first call returned.
    /// `item` must carry no `uuid:` or `sub:`, and the file no repeated uuid. A `uuid` that the
    /// parent, or an item above it, names in `sub:` is refused, as it would close a link cycle.
    pub fn add_sub_item(
        &mut self,
        parent: usize,
        mut item: TodoItem,
        uuid: Option<Uuid>,
    ) -> Result<Uuid, AddSubItemError> {
        let parent_uuid = self.link_uuid(parent, uuid)?;
        item.sub = Some(parent_uuid);
        self.add_item(item);
        Ok(parent_uuid)
    }

    /// Moves the item at `index`, with every item below it, under the item at `parent`, or to
    /// the top level for `None`, and returns the parent's uuid (`None` at the top level). The
    /// parent's uuid follows the rule of `add_sub_item`, including the `uuid` to pass when
    /// redoing the call on the file read again; at the top level `uuid` is ignored, and any
    /// `sub:` comes off, also one that names no item. Only the `sub:` of the item changes: its
    /// line keeps its place, and its former parent keeps its `uuid:`. A move to the parent the
    /// item has, or a top-level item to the top level, changes nothing. A done item, a done
    /// parent, and a parent that is the item or one below it are refused with nothing changed.
    /// The file must hold no repeated uuid. Does not save.
    pub fn set_parent(
        &mut self,
        index: usize,
        parent: Option<usize>,
        uuid: Option<Uuid>,
    ) -> Result<Option<Uuid>, SetParentError> {
        let Some(item) = self.items.get(index) else {
            return Err(SetParentError::OutOfBounds);
        };
        if item.done {
            return Err(SetParentError::DoneItem);
        }
        let sub = match parent {
            Some(parent) => {
                if self.sub_tree(index).contains(&parent) {
                    return Err(SetParentError::OwnTree);
                }
                Some(self.link_uuid(parent, uuid)?)
            }
            None => None,
        };
        self.items[index].sub = sub;
        Ok(sub)
    }

    /// The indices, ascending, that `set_parent(index, Some(parent), None)` accepts: the open
    /// items outside the own tree of the item at `index`, the parent it has included (a move to
    /// it changes nothing). Empty for a done item and for an index out of bounds. The file must
    /// hold no repeated uuid.
    pub fn possible_parents(&self, index: usize) -> Vec<usize> {
        if self.items.get(index).is_none_or(|item| item.done) {
            return Vec::new();
        }
        let own = self.sub_tree(index);
        (0..self.items.len())
            .filter(|i| !self.items[*i].done && own.binary_search(i).is_err())
            .collect()
    }

    /// The uuid sub-items of the item at `parent` name: its own, or `uuid` / a random one, which
    /// it then gets. Refuses a parent that is out of bounds or done, and a `uuid` another item has
    /// or that the parent or an item above it names in `sub:`; a refusal changes nothing.
    fn link_uuid(&mut self, parent: usize, uuid: Option<Uuid>) -> Result<Uuid, AddSubItemError> {
        let Some(above) = self.items.get(parent) else {
            return Err(AddSubItemError::OutOfBounds);
        };
        if above.done {
            return Err(AddSubItemError::DoneParent);
        }
        let parent_uuid = match (above.uuid, uuid) {
            (Some(own), _) => own,
            (None, Some(passed)) if self.items.iter().any(|i| i.uuid == Some(passed)) => {
                return Err(AddSubItemError::UuidInUse);
            }
            (None, Some(passed))
                if chain(&self.parents(), parent).any(|i| self.items[i].sub == Some(passed)) =>
            {
                return Err(AddSubItemError::LinkCycle);
            }
            (None, passed) => passed.unwrap_or_else(Uuid::new_v4),
        };
        self.items[parent].uuid = Some(parent_uuid);
        Ok(parent_uuid)
    }

    /// Removes the item at `index` and, recursively, every item whose `sub` is the uuid of a
    /// removed item. Returns the removed items in file order, or `None` if `index` is out of
    /// bounds.
    pub fn remove_item(&mut self, index: usize) -> Option<Vec<TodoItem>> {
        if index >= self.items.len() {
            return None;
        }
        Some(self.take_items(self.sub_tree(index)))
    }

    /// Takes the items at `indices`, ascending and in bounds, out of the list.
    fn take_items(&mut self, indices: Vec<usize>) -> Vec<TodoItem> {
        let mut marked = indices.into_iter().peekable();
        let (taken, kept) = std::mem::take(&mut self.items)
            .into_iter()
            .enumerate()
            .partition::<Vec<_>, _>(|(i, _)| marked.next_if_eq(i).is_some());
        self.items = kept.into_iter().map(|(_, item)| item).collect();
        taken.into_iter().map(|(_, item)| item).collect()
    }

    /// The indices of the items sharing a `uuid:`, one group per repeated uuid: indices
    /// ascending, groups ordered by their first.
    pub fn repeated_uuids(&self) -> Vec<Vec<usize>> {
        let mut groups: HashMap<Uuid, Vec<usize>> = HashMap::new();
        for (index, item) in self.items.iter().enumerate() {
            if let Some(uuid) = item.uuid {
                groups.entry(uuid).or_default().push(index);
            }
        }
        let mut repeated: Vec<Vec<usize>> = groups
            .into_values()
            .filter(|group| group.len() > 1)
            .collect();
        repeated.sort_unstable();
        repeated
    }

    /// Removes the `uuid:` of every item that repeats an earlier item's, so the first in file
    /// order keeps it and the sub-items. Returns the changed indices, ascending; does not save.
    pub fn remove_repeated_uuids(&mut self) -> Vec<usize> {
        let mut seen = HashSet::new();
        let mut changed = Vec::new();
        for (index, item) in self.items.iter_mut().enumerate() {
            if item.uuid.is_some_and(|uuid| !seen.insert(uuid)) {
                item.uuid = None;
                changed.push(index);
            }
        }
        changed
    }

    /// The file `archive` moves done items to, next to the todo file: `done.txt` for
    /// `todo.txt` (the todo.sh convention), `<stem>.done.<ext>` for any other file, so two todo
    /// files in one directory never share one.
    pub fn archive_path(&self) -> PathBuf {
        let path = Path::new(&self.file_name);
        if path.file_name().is_some_and(|name| name == "todo.txt") {
            return path.with_file_name("done.txt");
        }
        let mut name = OsString::from(path.file_stem().unwrap_or_default());
        name.push(".done");
        if let Some(extension) = path.extension() {
            name.push(".");
            name.push(extension);
        }
        path.with_file_name(name)
    }

    /// What `archive` would move and what it would hold back. A tree (an item without a parent,
    /// see `parents`, and everything below it) moves only when all its items are done and, with
    /// `completed_before`, completed before that date; a done item without a completion date
    /// counts as old. Writes nothing.
    pub fn archivable(&self, completed_before: Option<NaiveDate>) -> Archivable {
        let old: Vec<bool> = self
            .items
            .iter()
            .map(|item| {
                item.done
                    && match (completed_before, item.completion_date) {
                        (Some(cutoff), Some(completed)) => completed < cutoff,
                        _ => true,
                    }
            })
            .collect();
        let parents = self.parents();
        let roots: Vec<usize> = (0..old.len())
            .map(|i| chain(&parents, i).last().unwrap_or(i))
            .collect();
        let mut whole = vec![true; old.len()];
        for (i, &root) in roots.iter().enumerate() {
            whole[root] &= old[i];
        }
        let (moved, held) = (0..old.len())
            .filter(|&i| old[i])
            .partition(|&i| whole[roots[i]]);
        Archivable { moved, held }
    }

    /// Moves the trees `archivable` names to `archive_path()`, appending their lines in file
    /// order, and returns the moved items. The archive is written before the items leave the
    /// library, so an interruption before the caller's `save` duplicates them rather than losing
    /// them; on an error the library is unchanged. The todo file itself is not saved.
    pub fn archive(
        &mut self,
        completed_before: Option<NaiveDate>,
    ) -> Result<Vec<TodoItem>, std::io::Error> {
        let moved = self.archivable(completed_before).moved;
        if moved.is_empty() {
            return Ok(Vec::new());
        }
        let mut text: String = moved
            .iter()
            .map(|&i| format!("{}\n", self.items[i]))
            .collect();
        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(self.archive_path())?;
        if file.metadata()?.len() > 0 {
            let mut last = [0u8];
            file.seek(SeekFrom::End(-1))?;
            file.read_exact(&mut last)?;
            if last[0] != b'\n' {
                text.insert(0, '\n');
            }
        }
        file.write_all(text.as_bytes())?;
        Ok(self.take_items(moved))
    }

    pub fn list_items(&self) -> &Vec<TodoItem> {
        &self.items
    }

    pub fn clear_items(&mut self) {
        self.items.clear();
    }
    pub fn item_count(&self) -> usize {
        self.items.len()
    }

    /// Completes the item at `index` and every open item below it. Each recurring one gets its
    /// next occurrence appended, with copies of its sub-items, unless it is itself copied to the
    /// next occurrence of an item above it. Returns what it changed, or `None` if `index` is out
    /// of bounds.
    pub fn complete_item(&mut self, index: usize) -> Option<Completion> {
        self.complete_item_seeded(index, Uuid::new_v4())
    }

    /// `complete_item` with every uuid it makes decided by `seed`: a caller that redoes a
    /// completion on a file read again passes the same seed, and a new completion needs a new
    /// one, or it repeats the uuids of the first.
    pub fn complete_item_seeded(&mut self, index: usize, seed: Uuid) -> Option<Completion> {
        if index >= self.items.len() {
            return None;
        }
        let today = Local::now().date_naive();
        // The items are marked last: until then a sub-item done before this call is told apart
        // from one done by it, and copies are taken from open lines.
        let mut completed = self.sub_tree(index);
        completed.retain(|&i| !self.items[i].done);
        let mut walk: Vec<usize> = self
            .tree_order(&completed)
            .into_iter()
            .map(|row| row.index)
            .collect();
        // On a link cycle tree order follows the file, but the item of the call has to lead.
        walk.sort_by_key(|&i| i != index);
        let parents = self.parents();
        // Items that recur or are copied; none of them gets a second next occurrence.
        let mut claimed = HashSet::new();
        let mut next = Vec::new();
        for i in walk {
            if claimed.contains(&i) {
                continue;
            }
            let Some(mut occurrence) = next_occurrence(&self.items[i], today) else {
                continue;
            };
            // Claimed first, which also keeps it out of its own copies.
            claimed.insert(i);
            let tree = self.sub_tree(i);
            let earlier: HashSet<usize> = tree
                .iter()
                .filter(|&&j| self.items[j].done && self.items[j].recurrence.is_some())
                .flat_map(|&j| self.sub_tree(j))
                .collect();
            let copied: Vec<usize> = tree
                .into_iter()
                .filter(|j| !earlier.contains(j) && !claimed.contains(j))
                .collect();
            claimed.extend(&copied);
            // It stays a sub-item only under a parent that this completion leaves open.
            occurrence.sub = parents[i]
                .filter(|&p| !self.items[p].done && completed.binary_search(&p).is_err())
                .and(self.items[i].sub);
            next.push(self.items.len());
            self.push_next_occurrence(i, occurrence, &copied, seed);
        }
        for &i in &completed {
            self.items[i].done = true;
            self.items[i].completion_date = Some(today);
            // A done line reads `pri:X` as the priority: take the item as its saved line reads
            // back.
            if let Ok(item) = self.items[i].to_string().parse() {
                self.items[i] = item;
            }
        }
        Some(Completion { completed, next })
    }

    /// Appends `next`, the next occurrence of the item at `index`, and then an open copy of each
    /// item at `copied`, linked under `next` as it was under that item.
    fn push_next_occurrence(
        &mut self,
        index: usize,
        mut next: TodoItem,
        copied: &[usize],
        seed: Uuid,
    ) {
        let completed = &self.items[index];
        // By how much the date of the occurrence moved: its due date, else its threshold date.
        let shift = completed
            .due
            .zip(next.due)
            .or(completed.threshold.zip(next.threshold))
            .map(|(old, new)| new - old)
            .unwrap_or_default();
        let originals: Vec<TodoItem> = copied.iter().map(|&i| self.items[i].clone()).collect();
        // A uuid is given only where a copy links to it.
        let parents: HashSet<Uuid> = originals.iter().filter_map(|item| item.sub).collect();
        let new_uuid = |old: Uuid| derived_uuid(seed, old);
        let linked_uuid =
            |old: Option<Uuid>| old.filter(|uuid| parents.contains(uuid)).map(new_uuid);
        next.uuid = linked_uuid(completed.uuid);
        let creation_date = next.creation_date;
        self.items.push(next);
        self.items
            .extend(originals.into_iter().map(|original| TodoItem {
                done: false,
                completion_date: None,
                creation_date,
                due: original.due.map(|due| due + shift),
                threshold: original.threshold.map(|threshold| threshold + shift),
                uuid: linked_uuid(original.uuid),
                sub: original.sub.map(new_uuid),
                ..original
            }));
    }

    /// Reopens the item at `index` and every done item above it. Returns the indices of the items
    /// it reopened, the item first and then nearest parent first, or `None` if `index` is out of
    /// bounds.
    pub fn uncomplete_item(&mut self, index: usize) -> Option<Vec<usize>> {
        if index >= self.items.len() {
            return None;
        }
        let reopened: Vec<usize> = chain(&self.parents(), index)
            .filter(|&i| self.items[i].done)
            .collect();
        for &i in &reopened {
            self.items[i].done = false;
            self.items[i].completion_date = None;
            // The priority stays; `Display` writes it as `(X)` again on an open line.
        }
        Some(reopened)
    }

    /// Puts `item` in place of the item at `index`, keeping its position, and returns the old
    /// item; None = out of bounds. The new item is stored as given: no date is stamped.
    pub fn replace_item(&mut self, index: usize, item: TodoItem) -> Option<TodoItem> {
        let slot = self.items.get_mut(index)?;
        Some(std::mem::replace(slot, item))
    }

    /// Every project written on an item, with the number of open items that carry it: an item
    /// carries its own tags and those of its parents, at every level. Names are compared
    /// case-insensitively and spelled as first written in file order; the list is sorted by the
    /// lowercased name. A project no open item carries is listed with 0, and each item counts
    /// once.
    pub fn projects(&self) -> Vec<(TodoProject, usize)> {
        tally(&self.items, &self.parents(), |item| {
            item.projects.iter().map(|p| p.name.as_str())
        })
        .into_iter()
        .map(|(name, count)| (TodoProject { name }, count))
        .collect()
    }

    /// Every context written on an item with the number of open items that carry it, with the
    /// same rules as `projects`.
    pub fn contexts(&self) -> Vec<(TodoContext, usize)> {
        tally(&self.items, &self.parents(), |item| {
            item.contexts.iter().map(|c| c.name.as_str())
        })
        .into_iter()
        .map(|(name, count)| (TodoContext { name }, count))
        .collect()
    }

    /// The file indices, in file order, of the items that carry every one of `projects` and
    /// `contexts`, done items included. An item carries its own tags and those of its parents,
    /// at every level, unlike in `TodoItem::matches`.
    pub fn filter_items(&self, projects: &[TodoProject], contexts: &[TodoContext]) -> Vec<usize> {
        let all = 0..self.items.len();
        if projects.is_empty() && contexts.is_empty() {
            return all.collect();
        }
        let parents = self.parents();
        all.filter(|&i| {
            projects.iter().all(|wanted| {
                let wanted = std::slice::from_ref(wanted);
                chain(&parents, i).any(|j| self.items[j].matches(wanted, &[]))
            }) && contexts.iter().all(|wanted| {
                let wanted = std::slice::from_ref(wanted);
                chain(&parents, i).any(|j| self.items[j].matches(&[], wanted))
            })
        })
        .collect()
    }
}

/// The item at `index` and then its ancestors in `parents`, nearest first.
fn chain(parents: &[Option<usize>], index: usize) -> impl Iterator<Item = usize> {
    std::iter::successors(Some(index), |&i| parents[i])
}

/// The next occurrence of `item`, completed `today`, without `uuid:` or `sub:`; `None` if it
/// does not recur.
fn next_occurrence(item: &TodoItem, today: NaiveDate) -> Option<TodoItem> {
    let recurrence = item.recurrence.as_ref()?;
    let advance = |from: NaiveDate| match recurrence.unit {
        TodoRecurrenceUnit::Daily => from + Duration::days(recurrence.count as i64),
        TodoRecurrenceUnit::BusinessDay => add_business_days(from, recurrence.count),
        TodoRecurrenceUnit::Weekly => from + Duration::weeks(recurrence.count as i64),
        // Calendar months and years: a day the target month lacks becomes its last day.
        TodoRecurrenceUnit::Monthly => from
            .checked_add_months(Months::new(u32::from(recurrence.count)))
            .expect("a u16 count of months stays within chrono's date range"),
        TodoRecurrenceUnit::Yearly => from
            .checked_add_months(Months::new(u32::from(recurrence.count) * 12))
            .expect("a u16 count of years stays within chrono's date range"),
    };
    // Strict recurrence counts from the old date, normal recurrence from today.
    let base = |old: NaiveDate| if recurrence.strict { old } else { today };
    let (new_due, new_threshold) = match (item.due, item.threshold) {
        // The threshold date is advanced from a base shifted as the due date's base is: by the
        // interval for strict recurrence, keeping its distance to the new due date for normal
        // recurrence.
        (Some(due), threshold) => (
            Some(advance(base(due))),
            threshold.map(|threshold| advance(threshold + (base(due) - due))),
        ),
        // Only a threshold date: it moves, and no due date is added.
        (None, Some(threshold)) => (None, Some(advance(base(threshold)))),
        // Neither: due the interval from today, strict too (there is no old date).
        (None, None) => (Some(advance(today)), None),
    };
    // A copy of the completed item, so the next occurrence keeps its line's layout.
    Some(TodoItem {
        done: false,
        completion_date: None,
        creation_date: Some(today),
        due: new_due,
        threshold: new_threshold,
        uuid: None,
        sub: None,
        ..item.clone()
    })
}

struct Links {
    parents: Vec<Option<usize>>,
    /// As `TodoLibrary::link_cycles` returns them.
    cycles: Vec<Vec<usize>>,
    /// As `TodoLibrary::missing_parents` returns them.
    missing: Vec<usize>,
}

/// What a completion changed, as ascending indices into `items`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Completion {
    pub completed: Vec<usize>,
    /// The next occurrences appended; the copies of their sub-items are not listed.
    pub next: Vec<usize>,
}

/// What an archive finds, as ascending indices into `items`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Archivable {
    /// The items `archive` moves.
    pub moved: Vec<usize>,
    /// The done items old enough on their own that stay, as their tree has an open or a newer
    /// item.
    pub held: Vec<usize>,
}

/// One row of `TodoLibrary::tree_order`: an index into `items` and its depth, 0 at the top.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TreeRow {
    pub index: usize,
    pub depth: usize,
}

/// Why `TodoLibrary::add_sub_item` refused a call.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum AddSubItemError {
    #[error("the parent item does not exist")]
    OutOfBounds,
    #[error("a done item cannot get a sub-item")]
    DoneParent,
    #[error("another item already has that uuid")]
    UuidInUse,
    #[error("that uuid would close a link cycle")]
    LinkCycle,
}

/// Why `TodoLibrary::set_parent` refused a call.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum SetParentError {
    #[error("the item does not exist")]
    OutOfBounds,
    #[error("the parent of a done item cannot be changed")]
    DoneItem,
    #[error("an item cannot be moved under itself or an item below it")]
    OwnTree,
    #[error(transparent)]
    Parent(#[from] AddSubItemError),
}

/// A todo file that is a symbolic link, refused because files kept next to the todo file (the
/// archive) would land next to the link rather than the file.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("'{}' is a symbolic link to '{}'; open '{}' instead", link.display(), target.display(), target.display())]
pub struct SymlinkError {
    pub link: PathBuf,
    /// The file at the end of the link chain, or the path the link names when it does not exist.
    pub target: PathBuf,
}

/// Refuses `path` when it is a symbolic link, with an `InvalidInput` error carrying a
/// `SymlinkError`. Links among its parent directories are allowed: they change the path's
/// spelling, not the directory the file is in. A missing path passes.
pub fn refuse_symlink(path: &Path) -> std::io::Result<()> {
    match link_target(path)? {
        None => Ok(()),
        Some(target) => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            SymlinkError {
                link: path.to_path_buf(),
                target,
            },
        )),
    }
}

/// The file a symbolic link at `path` leads to: the end of the link chain, or for a dangling
/// link the path it names. `None` when `path` is missing or not a link.
fn link_target(path: &Path) -> std::io::Result<Option<PathBuf>> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !metadata.file_type().is_symlink() {
        return Ok(None);
    }
    Ok(Some(match std::fs::canonicalize(path) {
        Ok(target) => target,
        Err(_) => {
            let named = std::fs::read_link(path)?;
            path.parent().unwrap_or(Path::new("")).join(named)
        }
    }))
}

/// Writes a temporary file next to `path` and renames it over the original, keeping the
/// original's permissions. A symbolic link stays a link: the file it leads to is replaced. A
/// read-only file is refused with `PermissionDenied`, as writing it in place would be.
pub fn write_atomic(path: &Path, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    let target = link_target(path)?.unwrap_or_else(|| path.to_path_buf());
    let Some(name) = target.file_name() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the path does not name a file",
        ));
    };
    let permissions = match std::fs::metadata(&target) {
        Ok(metadata) if metadata.permissions().readonly() => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the file is read-only",
            ));
        }
        Ok(metadata) => Some(metadata.permissions()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    // Hidden, and never one of the names rtm commits, should a crash leave it behind.
    let mut temp_name = OsString::from(".");
    temp_name.push(name);
    temp_name.push(format!(".{}.tmp", Uuid::new_v4()));
    let temp = target.with_file_name(temp_name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let contents = contents.as_ref();
    let result = (|| {
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, &target)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

/// The date `count` business days after `from`, skipping Saturdays and Sundays as topydo and
/// SimpleTask do (no holidays): each step lands on a weekday, so Saturday + 1 is Monday.
fn add_business_days(from: NaiveDate, count: u16) -> NaiveDate {
    let mut date = from;
    for _ in 0..count {
        date += Duration::days(1);
        while matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
            date += Duration::days(1);
        }
    }
    date
}

/// The uuid of the copy of the item with uuid `original` in the completion seeded with `seed`.
/// It depends on nothing else, so a redo on a file that gained or lost items makes it again.
fn derived_uuid(seed: Uuid, original: Uuid) -> Uuid {
    let bytes = (seed.as_u128() ^ original.as_u128()).to_be_bytes();
    uuid::Builder::from_random_bytes(bytes).into_uuid()
}

/// The listing behind `projects` and `contexts`, from the tag names `names` reads off one item.
/// Tags no open item carries are kept with 0, so done items stay reachable through the filter.
fn tally<'a, N>(
    items: &'a [TodoItem],
    parents: &[Option<usize>],
    names: impl Fn(&'a TodoItem) -> N,
) -> Vec<(String, usize)>
where
    N: Iterator<Item = &'a str>,
{
    let mut tags: BTreeMap<String, (String, usize)> = BTreeMap::new();
    // All entries before any count, so a sub-item never brings its parent's spelling forward.
    for name in items.iter().flat_map(&names) {
        tags.entry(name.to_lowercase())
            .or_insert_with(|| (name.to_string(), 0));
    }
    for (index, _) in items.iter().enumerate().filter(|(_, item)| !item.done) {
        // A set: a tag carried twice (`+a +A`, or by an item and its parent) counts once.
        let carried: HashSet<String> = chain(parents, index)
            .flat_map(|i| names(&items[i]))
            .map(str::to_lowercase)
            .collect();
        for key in carried {
            tags.entry(key).and_modify(|entry| entry.1 += 1);
        }
    }
    tags.into_values().collect()
}

#[cfg(test)]
#[path = "tests/todo_library_support_tests.rs"]
mod support_tests;

#[cfg(test)]
#[path = "tests/todo_library_sub_items_tests.rs"]
mod sub_items_tests;

#[cfg(test)]
#[path = "tests/todo_library_tree_tests.rs"]
mod tree_tests;

#[cfg(test)]
#[path = "tests/todo_library_file_tests.rs"]
mod file_tests;

#[cfg(test)]
#[path = "tests/todo_library_completion_tests.rs"]
mod completion_tests;

#[cfg(test)]
#[path = "tests/todo_library_items_tests.rs"]
mod items_tests;

#[cfg(test)]
#[path = "tests/todo_library_tags_tests.rs"]
mod tags_tests;

#[cfg(test)]
#[path = "tests/todo_library_inherited_tags_tests.rs"]
mod inherited_tags_tests;

#[cfg(test)]
#[path = "tests/todo_library_archive_tests.rs"]
mod archive_tests;

#[cfg(test)]
#[path = "tests/todo_library_atomic_write_tests.rs"]
mod atomic_write_tests;

#[cfg(test)]
#[path = "tests/todo_library_uuids_tests.rs"]
mod uuids_tests;

#[cfg(test)]
#[path = "tests/todo_library_copies_tests.rs"]
mod copies_tests;

#[cfg(test)]
#[path = "tests/todo_library_cycles_tests.rs"]
mod cycles_tests;

#[cfg(test)]
#[path = "tests/todo_library_missing_parents_tests.rs"]
mod missing_parents_tests;

#[cfg(test)]
#[path = "tests/todo_library_set_parent_tests.rs"]
mod set_parent_tests;
