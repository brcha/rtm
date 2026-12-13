use crate::todo_context::TodoContext;
use crate::todo_priority::TodoPriority;
use crate::todo_project::TodoProject;
use crate::todo_recurrence::TodoRecurrence;
use chrono::NaiveDate;
use std::fmt::{Display, Formatter};
use std::str::FromStr;

use crate::todo_context::TodoContextParseError;
use crate::todo_priority::TodoPriorityParseError;
use crate::todo_project::TodoProjectParseError;
use crate::todo_recurrence::TodoRecurrenceParseError;
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct TodoItem {
    pub done: bool,
    pub priority: TodoPriority,
    pub completion_date: Option<NaiveDate>,
    pub creation_date: Option<NaiveDate>, // must exist if completion date is set
    pub description: String,
    pub projects: Vec<TodoProject>,
    pub contexts: Vec<TodoContext>,
    pub due: Option<NaiveDate>,
    pub recurrence: Option<TodoRecurrence>,
    pub threshold: Option<NaiveDate>,
    pub uuid: Option<Uuid>,
    pub sub: Option<Uuid>,
    /// The line the item was read from, so `Display` writes back what did not change; `None`
    /// for an item built in code.
    pub layout: Option<Layout>,
}

/// Equality compares what the item says, not how its line was spelled: `layout` is left out.
/// A new field must be added here too.
impl PartialEq for TodoItem {
    fn eq(&self, other: &Self) -> bool {
        self.done == other.done
            && self.priority == other.priority
            && self.completion_date == other.completion_date
            && self.creation_date == other.creation_date
            && self.description == other.description
            && self.projects == other.projects
            && self.contexts == other.contexts
            && self.due == other.due
            && self.recurrence == other.recurrence
            && self.threshold == other.threshold
            && self.uuid == other.uuid
            && self.sub == other.sub
    }
}

impl Eq for TodoItem {}

/// The layout of a line as read: its text, where each word stands and what it set, and the
/// fields as read. Opaque outside this crate, which can only write `layout: None`.
#[derive(Clone, Debug)]
pub struct Layout {
    text: String,
    /// Where the head (`x`, `(A)`, the completion and creation dates) ends; 0 without one.
    head_end: usize,
    /// A done line with its priority as `(A)` between the `x` and the dates, as some clients
    /// write it: it is written back in the specification's form, with the priority as `pri:A`.
    priority_in_head: bool,
    tokens: Vec<Token>,
    /// The fields as read, with no layout of their own.
    read: Box<TodoItem>,
}

#[derive(Clone, Debug)]
struct Token {
    start: usize,
    end: usize,
    kind: WordKind,
}

/// What a word after the head set. `Pri` is a `pri:` tag that set the priority (only one on a
/// done line does); one that did not, like any unreadable tag, is a description `Word`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WordKind {
    Word,
    Project,
    Context,
    Due,
    Recurrence,
    Threshold,
    Uuid,
    Sub,
    Pri,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum TodoItemParseError {
    #[error("invalid uuid")]
    Uuid(#[from] uuid::Error),
    #[error("invalid date")]
    Date(#[from] chrono::ParseError),
    #[error("invalid priority")]
    Priority(#[from] TodoPriorityParseError),
    #[error("invalid project")]
    Project(#[from] TodoProjectParseError),
    #[error("invalid context")]
    Context(#[from] TodoContextParseError),
    #[error("invalid recurrence")]
    Recurrence(#[from] TodoRecurrenceParseError),
    #[error("conflicting priorities: ({0}) and pri:{1}")]
    ConflictingPriority(char, char),
}

/// Dates a user may not enter together; lines already in a file are never checked.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum TodoItemDateError {
    #[error("threshold date {threshold} is after due date {due}")]
    ThresholdAfterDue {
        threshold: NaiveDate,
        due: NaiveDate,
    },
}

/// Entered text that would be written as more than one line.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("give exactly one todo.txt line, without line breaks")]
pub struct TodoItemLineError;

/// Entered text that sets a `uuid:` or `sub:` tag.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("uuid: and sub: tags are set by linking items and cannot be typed")]
pub struct TodoItemLinkError;

impl FromStr for TodoItem {
    type Err = TodoItemParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Each word with its byte offset in the line, for the layout.
        let words: Vec<(usize, &str)> = s
            .split_whitespace()
            .map(|word| (word.as_ptr() as usize - s.as_ptr() as usize, word))
            .collect();
        // The head starts the line; `x` and `(X)` count only when a space follows them.
        let head_word = |index: usize, spaced: bool| {
            let &(start, word) = words.get(index)?;
            let rest = &s[start + word.len()..];
            ((index > 0 || start == 0) && (!spaced || rest.is_empty() || rest.starts_with(' ')))
                .then_some(word)
        };
        let mut index = 0;

        let mut done = false;
        if head_word(index, true) == Some("x") {
            done = true;
            index += 1;
        }

        // A `(X)` whose letter is not A-Z (`(b)`, `(1)`) is not a priority: the word starts
        // the description.
        let mut priority = TodoPriority { priority: None };
        if let Some(prio_str) = head_word(index, true)
            && prio_str.starts_with('(')
            && prio_str.ends_with(')')
            && prio_str.len() == 3
            && let Ok(prio) = TodoPriority::from_str(prio_str)
        {
            priority = prio;
            index += 1;
        }
        // Whether the leading `(X)` form was seen, to detect a conflict with a `pri:Y` tag.
        let priority_from_parens = priority.priority.is_some();

        let mut completion_date = None;
        let mut creation_date = None;

        if done {
            if let Some(date_str) = head_word(index, false)
                && let Some(date) = strict_date(date_str)
            {
                completion_date = Some(date);
                index += 1;
            }
            if let Some(date_str) = head_word(index, false)
                && let Some(date) = strict_date(date_str)
            {
                creation_date = Some(date);
                index += 1;
            }
        } else if let Some(date_str) = head_word(index, false)
            && let Some(date) = strict_date(date_str)
        {
            creation_date = Some(date);
            index += 1;
        }

        let head_end = match index {
            0 => 0,
            n => words[n - 1].0 + words[n - 1].1.len(),
        };
        let mut tokens = Vec::with_capacity(words.len() - index);
        let mut projects = vec![];
        let mut contexts = vec![];
        let mut due = None;
        let mut recurrence = None;
        let mut threshold = None;
        let mut uuid: Option<Uuid> = None;
        let mut sub: Option<Uuid> = None;
        let mut clean_description_parts = vec![];

        // A known tag whose value cannot be read (`due:soon`, `rec:often`, `uuid:nope`) does
        // not match its branch and falls through to plain description text, so every line
        // parses and TodoLibrary::load never drops one.
        for &(start, word) in &words[index..] {
            let kind = if word.starts_with('+') && word.len() > 1 {
                let project = TodoProject::from_str(word)?;
                projects.push(project);
                WordKind::Project
            } else if word.starts_with('@') && word.len() > 1 {
                let context = TodoContext::from_str(word)?;
                contexts.push(context);
                WordKind::Context
            } else if word.starts_with("due:")
                && word.len() > 5
                && let Some(date) = strict_date(&word[4..])
            {
                due = Some(date);
                WordKind::Due
            } else if word.starts_with("rec:")
                && word.len() > 4
                && let Ok(rec) = TodoRecurrence::from_str(&word[4..])
            {
                recurrence = Some(rec);
                WordKind::Recurrence
            } else if word.starts_with("t:")
                && word.len() > 2
                && let Some(date) = strict_date(&word[2..])
            {
                threshold = Some(date);
                WordKind::Threshold
            } else if word.starts_with("uuid:")
                && word.len() > 5
                && let Ok(parsed_uuid) = Uuid::parse_str(&word[5..])
            {
                uuid = Some(parsed_uuid);
                WordKind::Uuid
            } else if word.starts_with("sub:")
                && word.len() > 4
                && let Ok(parsed_sub) = Uuid::parse_str(&word[4..])
            {
                sub = Some(parsed_sub);
                WordKind::Sub
            } else if done
                && word.starts_with("pri:")
                && word.len() > 4
                && let Ok(parsed) = TodoPriority::from_tag_value(&word[4..])
                // The specification names `pri:` only to keep a complete task's priority: on
                // an open line it is an ordinary tag, as is a `pri:` that disagrees with the
                // leading `(X)`, which keeps the priority.
                && (!priority_from_parens || priority.priority == parsed.priority)
            {
                priority = parsed;
                WordKind::Pri
            } else {
                clean_description_parts.push(word.to_string());
                WordKind::Word
            };
            tokens.push(Token {
                start,
                end: start + word.len(),
                kind,
            });
        }

        let description = clean_description_parts.join(" ");

        let read = TodoItem {
            done,
            priority,
            completion_date,
            creation_date,
            description,
            projects,
            contexts,
            due,
            recurrence,
            threshold,
            uuid,
            sub,
            layout: None,
        };
        Ok(TodoItem {
            layout: Some(Layout {
                text: s.to_owned(),
                head_end,
                priority_in_head: done && priority_from_parens,
                tokens,
                read: Box::new(read.clone()),
            }),
            ..read
        })
    }
}

impl Display for TodoItem {
    fn fmt(&self, f: &mut Formatter) -> std::fmt::Result {
        match &self.layout {
            // A line rtm did not change is written as it was read.
            Some(layout) if *self == *layout.read && !layout.priority_in_head => {
                write!(f, "{}", layout.text)
            }
            // A line with no words has no place to patch.
            Some(layout) if layout.head_end > 0 || !layout.tokens.is_empty() => {
                write!(f, "{}", self.patched(layout))
            }
            _ => write!(f, "{}", self.rebuilt()),
        }
    }
}

impl TodoItem {
    /// The head of the line: `x` and the dates for a done item, `(A)` and the creation date for
    /// an open one.
    fn head(&self) -> Vec<String> {
        let mut parts: Vec<String> = Vec::new();

        if self.done {
            parts.push("x".to_string());
        } else if self.priority.priority.is_some() {
            parts.push(self.priority.to_string());
        }

        if self.done {
            // A lone date on a done line would be read back as the completion date, so the
            // creation date is written only after one.
            if let Some(cd) = self.completion_date {
                parts.push(cd.format("%Y-%m-%d").to_string());
                if let Some(cd) = self.creation_date {
                    parts.push(cd.format("%Y-%m-%d").to_string());
                }
            }
        } else if let Some(cd) = self.creation_date {
            parts.push(cd.format("%Y-%m-%d").to_string());
        }
        parts
    }

    /// The `pri:` tag that carries a done item's priority; an open item's is in the head.
    fn pri_tag(&self) -> Option<String> {
        match self.priority.priority {
            Some(p) if self.done => Some(format!("pri:{}", (p + b'A') as char)),
            _ => None,
        }
    }

    /// The line built from the fields alone, for an item built in code: the head, the
    /// description, then the tags in a fixed order.
    fn rebuilt(&self) -> String {
        // Joined with single spaces, so an absent field never doubles a space.
        let mut parts = self.head();

        if !self.description.is_empty() {
            parts.push(self.description.clone());
        }

        parts.extend(self.pri_tag());
        parts.extend(self.projects.iter().map(ToString::to_string));
        parts.extend(self.contexts.iter().map(ToString::to_string));
        parts.extend(self.due_tag());
        parts.extend(self.recurrence_tag());
        parts.extend(self.threshold_tag());
        parts.extend(self.uuid_tag());
        parts.extend(self.sub_tag());
        parts.join(" ")
    }

    fn due_tag(&self) -> Option<String> {
        self.due.map(|d| format!("due:{}", d.format("%Y-%m-%d")))
    }

    fn recurrence_tag(&self) -> Option<String> {
        self.recurrence.as_ref().map(|r| format!("rec:{r}"))
    }

    fn threshold_tag(&self) -> Option<String> {
        self.threshold
            .map(|t| format!("t:{}", t.format("%Y-%m-%d")))
    }

    fn uuid_tag(&self) -> Option<String> {
        self.uuid.map(|u| format!("uuid:{u}"))
    }

    fn sub_tag(&self) -> Option<String> {
        self.sub.map(|s| format!("sub:{s}"))
    }

    /// The line as read, changed only where a field differs from what was read: a new head
    /// for completion, priority and dates; a changed tag in place; a removed tag with the
    /// whitespace before it; a new tag at the end of the line; for a changed description, only
    /// the words between the part it shares with the old one at the start and at the end.
    fn patched(&self, layout: &Layout) -> String {
        let read = &*layout.read;
        let text = layout.text.as_str();
        let mut edits = Edits::new(text);
        let of = |kind: WordKind| layout.tokens.iter().filter(move |t| t.kind == kind);

        let priority_changed =
            self.done != read.done || self.priority != read.priority || layout.priority_in_head;
        let head_changed = priority_changed
            || self.completion_date != read.completion_date
            || self.creation_date != read.creation_date;
        if head_changed {
            let head = self.head().join(" ");
            match (layout.head_end, head.is_empty()) {
                // Leading whitespace goes: after it, the head would read as text.
                (0, false) => {
                    let lead = text.len() - text.trim_start().len();
                    edits.replace(0, lead, format!("{head} "))
                }
                (end, _) => edits.replace(0, end, head),
            }
        }

        // Description words: keep the common start and end, replace the middle.
        let old: Vec<&Token> = of(WordKind::Word).collect();
        let old_words: Vec<&str> = old.iter().map(|t| &text[t.start..t.end]).collect();
        let new_words: Vec<&str> = self.description.split_whitespace().collect();
        if old_words != new_words {
            let prefix = old_words
                .iter()
                .zip(&new_words)
                .take_while(|(a, b)| a == b)
                .count();
            let suffix = old_words[prefix..]
                .iter()
                .rev()
                .zip(new_words[prefix..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            let old_middle = &old[prefix..old.len() - suffix];
            let new_middle = new_words[prefix..new_words.len() - suffix].join(" ");
            match old_middle.split_first() {
                Some((first, rest)) => {
                    if new_middle.is_empty() {
                        edits.remove(first);
                    } else {
                        edits.replace(first.start, first.end, new_middle);
                    }
                    rest.iter().for_each(|t| edits.remove(t));
                }
                None if prefix > 0 => {
                    let at = old[prefix - 1].end;
                    edits.replace(at, at, format!(" {new_middle}"));
                }
                None if suffix > 0 => {
                    let at = old[prefix].start;
                    edits.replace(at, at, format!("{new_middle} "));
                }
                None => match layout.tokens.first() {
                    // shortcut: when the first tag is removed in the same edit, the space
                    // written here doubles the one left after it; patch it if a frontend ever
                    // saves both changes at once on a line without a head or description.
                    Some(first) if layout.head_end == 0 => {
                        edits.replace(first.start, first.start, format!("{new_middle} "))
                    }
                    _ => edits.replace(layout.head_end, layout.head_end, format!(" {new_middle}")),
                },
            }
        }

        let mut appended: Vec<String> = Vec::new();
        if priority_changed {
            of(WordKind::Pri).for_each(|t| edits.remove(t));
            appended.extend(self.pri_tag());
        }
        appended.extend(tags(
            &mut edits,
            of(WordKind::Project),
            &read.projects,
            &self.projects,
        ));
        appended.extend(tags(
            &mut edits,
            of(WordKind::Context),
            &read.contexts,
            &self.contexts,
        ));
        for (kind, changed, tag) in [
            (WordKind::Due, self.due != read.due, self.due_tag()),
            (
                WordKind::Recurrence,
                self.recurrence != read.recurrence,
                self.recurrence_tag(),
            ),
            (
                WordKind::Threshold,
                self.threshold != read.threshold,
                self.threshold_tag(),
            ),
            (WordKind::Uuid, self.uuid != read.uuid, self.uuid_tag()),
            (WordKind::Sub, self.sub != read.sub, self.sub_tag()),
        ] {
            if !changed {
                continue;
            }
            let tokens: Vec<&Token> = of(kind).collect();
            match (tag, tokens.last()) {
                // The last one is the one that set the field.
                (Some(tag), Some(last)) => edits.replace(last.start, last.end, tag),
                (Some(tag), None) => appended.push(tag),
                (None, _) => tokens.iter().for_each(|t| edits.remove(t)),
            }
        }
        if !appended.is_empty() {
            let at = layout.tokens.last().map_or(layout.head_end, |t| t.end);
            edits.replace(at, at, format!(" {}", appended.join(" ")));
        }

        let line = edits.apply();
        // A removed head or first word leaves the whitespace after it at the start of the line.
        if text.starts_with(char::is_whitespace) {
            line
        } else {
            line.trim_start().to_owned()
        }
    }
}

/// Keeps the tag tokens whose tag is still listed (matched in order, so a repeated tag stays as
/// often as it is still listed), removes the others and returns the new tags to append.
fn tags<'a, T: PartialEq + Display>(
    edits: &mut Edits,
    tokens: impl Iterator<Item = &'a Token>,
    read: &[T],
    current: &[T],
) -> Vec<String> {
    let mut unmatched: Vec<&T> = current.iter().collect();
    for (token, tag) in tokens.zip(read) {
        match unmatched.iter().position(|t| *t == tag) {
            Some(i) => {
                unmatched.remove(i);
            }
            None => edits.remove(token),
        }
    }
    unmatched.iter().map(ToString::to_string).collect()
}

/// Replacements of byte ranges of a line, applied together.
struct Edits<'a> {
    text: &'a str,
    edits: Vec<(usize, usize, String)>,
}

impl<'a> Edits<'a> {
    fn new(text: &'a str) -> Self {
        Edits {
            text,
            edits: Vec::new(),
        }
    }

    fn replace(&mut self, start: usize, end: usize, with: String) {
        self.edits.push((start, end, with));
    }

    /// Removes a word with the whitespace before it. Removals of neighbouring words never
    /// overlap; whitespace left at the start of the line is trimmed by `patched`.
    fn remove(&mut self, token: &Token) {
        let start = self.text[..token.start].trim_end().len();
        self.edits.push((start, token.end, String::new()));
    }

    fn apply(mut self) -> String {
        // From the end of the line, so earlier offsets stay valid; at one offset, a removal
        // before an insertion.
        self.edits
            .sort_by_key(|&(start, end, _)| std::cmp::Reverse((start, end)));
        let mut line = self.text.to_owned();
        for (start, end, with) in self.edits {
            line.replace_range(start..end, &with);
        }
        line
    }
}

impl TodoItem {
    pub fn add_subtask(&self, child: &TodoItem) -> (Option<TodoItem>, TodoItem) {
        let new_uuid = if let Some(existing_uuid) = self.uuid {
            existing_uuid
        } else {
            Uuid::new_v4()
        };
        let new_parent = if self.uuid.is_none() {
            let mut p = self.clone();
            p.uuid = Some(new_uuid);
            Some(p)
        } else {
            None
        };
        let mut new_child = child.clone();
        new_child.sub = Some(new_uuid);
        (new_parent, new_child)
    }

    pub fn set_done(&self, done: bool) -> TodoItem {
        TodoItem {
            done,
            ..self.clone()
        }
    }

    pub fn set_priority(&self, priority: TodoPriority) -> TodoItem {
        TodoItem {
            priority,
            ..self.clone()
        }
    }

    pub fn set_completion_date(&self, completion_date: Option<NaiveDate>) -> TodoItem {
        TodoItem {
            completion_date,
            ..self.clone()
        }
    }

    pub fn set_creation_date(&self, creation_date: Option<NaiveDate>) -> TodoItem {
        TodoItem {
            creation_date,
            ..self.clone()
        }
    }

    pub fn set_description(&self, description: String) -> TodoItem {
        TodoItem {
            description,
            ..self.clone()
        }
    }

    pub fn set_projects(&self, projects: Vec<TodoProject>) -> TodoItem {
        TodoItem {
            projects,
            ..self.clone()
        }
    }

    pub fn add_project(&self, project: TodoProject) -> TodoItem {
        let mut new_projects = self.projects.clone();
        new_projects.push(project);
        TodoItem {
            projects: new_projects,
            ..self.clone()
        }
    }

    pub fn remove_project(&self, project: &TodoProject) -> Option<TodoItem> {
        if let Some(pos) = self.projects.iter().position(|p| p == project) {
            let mut new_projects = self.projects.clone();
            new_projects.remove(pos);
            Some(TodoItem {
                projects: new_projects,
                ..self.clone()
            })
        } else {
            None
        }
    }

    pub fn set_contexts(&self, contexts: Vec<TodoContext>) -> TodoItem {
        TodoItem {
            contexts,
            ..self.clone()
        }
    }

    pub fn add_context(&self, context: TodoContext) -> TodoItem {
        let mut new_contexts = self.contexts.clone();
        new_contexts.push(context);
        TodoItem {
            contexts: new_contexts,
            ..self.clone()
        }
    }

    pub fn remove_context(&self, context: &TodoContext) -> Option<TodoItem> {
        if let Some(pos) = self.contexts.iter().position(|c| c == context) {
            let mut new_contexts = self.contexts.clone();
            new_contexts.remove(pos);
            Some(TodoItem {
                contexts: new_contexts,
                ..self.clone()
            })
        } else {
            None
        }
    }

    pub fn set_due(&self, due: Option<NaiveDate>) -> TodoItem {
        TodoItem {
            due,
            ..self.clone()
        }
    }

    pub fn set_recurrence(&self, recurrence: Option<TodoRecurrence>) -> TodoItem {
        TodoItem {
            recurrence,
            ..self.clone()
        }
    }

    pub fn set_threshold(&self, threshold: Option<NaiveDate>) -> TodoItem {
        TodoItem {
            threshold,
            ..self.clone()
        }
    }

    /// Whether the item carries every one of `projects` and every one of `contexts`, names
    /// compared case-insensitively (`+Work` matches `+work`). Empty lists match every item.
    pub fn matches(&self, projects: &[TodoProject], contexts: &[TodoContext]) -> bool {
        projects.iter().all(|wanted| {
            self.projects
                .iter()
                .any(|p| same_name(&p.name, &wanted.name))
        }) && contexts.iter().all(|wanted| {
            self.contexts
                .iter()
                .any(|c| same_name(&c.name, &wanted.name))
        })
    }

    /// Refuses a threshold date after the due date; the same day is allowed.
    pub fn check_dates(&self) -> Result<(), TodoItemDateError> {
        match (self.threshold, self.due) {
            (Some(threshold), Some(due)) if threshold > due => {
                Err(TodoItemDateError::ThresholdAfterDue { threshold, due })
            }
            _ => Ok(()),
        }
    }

    /// Refuses a `uuid:` or `sub:` that differs from `current`'s, so any without a `current`.
    /// For entered text: the library never calls it.
    pub fn check_links(&self, current: Option<&TodoItem>) -> Result<(), TodoItemLinkError> {
        let kept = |own: Option<Uuid>, old: Option<Uuid>| own.is_none() || own == old;
        if kept(self.uuid, current.and_then(|item| item.uuid))
            && kept(self.sub, current.and_then(|item| item.sub))
        {
            Ok(())
        } else {
            Err(TodoItemLinkError)
        }
    }

    pub fn without_links(&self) -> TodoItem {
        TodoItem {
            uuid: None,
            sub: None,
            ..self.clone()
        }
    }

    /// Refuses entered text holding `\n` or `\r`: the parser keeps it, so it would be saved as
    /// several lines. `from_str` does not check, so a line already in a file loads and saves
    /// unchanged.
    pub fn check_one_line(text: &str) -> Result<(), TodoItemLineError> {
        if text.contains(['\n', '\r']) {
            Err(TodoItemLineError)
        } else {
            Ok(())
        }
    }

    /// Not actionable yet: it has a threshold or due date, and every one it has is after `today`.
    pub fn is_future(&self, today: NaiveDate) -> bool {
        let dates = [self.threshold, self.due];
        dates.iter().any(Option::is_some) && dates.iter().flatten().all(|&date| date > today)
    }

    /// The words of the item's line after its head, in written order, with what each set. The
    /// line is printed and read again, so an item changed since it was read gives its new line.
    pub fn words(&self) -> Vec<(WordKind, String)> {
        let line = self.to_string();
        let Some(layout) = line.parse::<TodoItem>().ok().and_then(|item| item.layout) else {
            return Vec::new();
        };
        (layout.tokens.iter())
            .map(|t| (t.kind, layout.text[t.start..t.end].to_owned()))
            .collect()
    }
}

/// Which items a date filter selects: rtmcli's `today`, `week`, ... and the MCP `due` argument.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DateFilter {
    #[default]
    All,
    /// Due or threshold date today.
    Today,
    /// Due or threshold date within the next 7 days, today included.
    Week,
    /// Due before today.
    Overdue,
    /// Not actionable yet (`TodoItem::is_future`).
    Future,
}

impl DateFilter {
    pub fn matches(self, item: &TodoItem, today: NaiveDate) -> bool {
        let due_or_threshold_within = |days| {
            let last = today + chrono::Duration::days(days);
            [item.due, item.threshold]
                .into_iter()
                .flatten()
                .any(|date| date >= today && date <= last)
        };
        match self {
            DateFilter::All => true,
            DateFilter::Today => due_or_threshold_within(0),
            DateFilter::Week => due_or_threshold_within(6),
            DateFilter::Overdue => item.due.is_some_and(|due| due < today),
            DateFilter::Future => item.is_future(today),
        }
    }
}

/// A date in exactly the `YYYY-MM-DD` form the specification requires. chrono's `%Y-%m-%d`
/// alone also takes `2011-3-2` and `11-03-02`, which are text.
pub fn strict_date(word: &str) -> Option<NaiveDate> {
    let shape = word.len() == 10
        && word.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    shape
        .then(|| NaiveDate::parse_from_str(word, "%Y-%m-%d").ok())
        .flatten()
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

#[cfg(test)]
#[path = "tests/todo_item_parsing_tests.rs"]
mod parsing_tests;

#[cfg(test)]
#[path = "tests/todo_item_display_tests.rs"]
mod display_tests;

#[cfg(test)]
#[path = "tests/todo_item_editing_tests.rs"]
mod editing_tests;

#[cfg(test)]
#[path = "tests/todo_item_filter_tests.rs"]
mod filter_tests;

#[cfg(test)]
#[path = "tests/todo_item_layout_tests.rs"]
mod layout_tests;

#[cfg(test)]
#[path = "tests/todo_item_dates_tests.rs"]
mod dates_tests;

#[cfg(test)]
#[path = "tests/todo_item_input_tests.rs"]
mod input_tests;

#[cfg(test)]
#[path = "tests/todo_item_words_tests.rs"]
mod words_tests;
