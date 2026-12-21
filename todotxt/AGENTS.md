# AGENTS.md — todotxt

The core library: parsing, printing and changing todo.txt files. No UI, no binary.

- Parse errors are `thiserror` enums keeping their source with `#[from]` and deriving `Clone, Debug, Eq, PartialEq`.
- `TodoItem::from_str` accepts every line: an unreadable known tag or priority stays text in the description, as `load` drops lines that fail to parse.
- `Display` writes a line back byte for byte unless a field changed, and then patches only that part.
- `TodoItem`'s `PartialEq` is written by hand and ignores `layout`: a new field must be added there.
- Only `add_item` stamps creation dates; `Display` never writes a creation date on a done line without a completion date (it would read back as the completion date).
- Library mutations never save: the caller saves and, in a repository, commits.
- `save` writes through `write_atomic`; never write a todo file in place.
- `archive` appends to the archive before removing the items, so an interruption duplicates them, never loses them; the caller saves and commits both files.
- `archive` moves an item only with its whole tree (its root by `parents`), once every item in it is done and old enough; `archivable` is the one statement of that rule, and frontends ask it, never repeat it.
- `check_dates`, `check_links` and `check_one_line` are for entered text: every frontend calls them, the library never does, so existing lines load and save unchanged.
- A `uuid:` is unique in a file and given to an item only when another item is first linked under it; `repeated_uuids` finds a file that breaks this, and only `remove_repeated_uuids` takes a `uuid:` off an item in a file.
- An item's parent is the first item in file order whose `uuid` equals its `sub`; with a missing parent or on a link cycle it is top-level (`parents`), and every walk over the links terminates on a cycle.
- `link_cycles` reports the cycles `parents` unlinks, from the same pass, so the two never disagree; `remove_link_cycles` takes the `sub:` off their items and leaves every `uuid:`, and `add_sub_item` and `set_parent` refuse a uuid that would close one.
- A move within a file goes through `set_parent`, never through writing `sub`, as it alone refuses a done item, a done parent and the item's own tree; the line keeps its place and the former parent its `uuid:`; `possible_parents` is the one statement of which items can be an item's parent, and frontends ask it, never repeat it.
- `missing_parents` reports the items whose `sub:` names no item, from the pass that resolves `parents`; `remove_missing_parents` takes that `sub:` off and changes no item's parent.
- Completing an item completes the open items below it and reopening one reopens the done items above it, never the reverse; a completion does not touch an item already done.
- A next occurrence keeps its `sub` only under a parent that stays open; an item copied to a next occurrence above it gets none of its own, and a recurring sub-item done before the completion is not copied, with everything below it.
- A sub-item carries its parents' projects and contexts only in `filter_items`, `projects` and `contexts`, never in a line; `TodoItem::matches` judges one item alone, so frontends filter by tag through `filter_items`.
- A completion makes every new uuid from its seed and the copied item's own uuid (`complete_item_seeded`), never a random one per item, so a redo with the same seed writes the same file.
- The lock directory (`write_lock::lock_dir()`) is never next to the todo file and never depends on the environment, as MCP clients start servers without `XDG_RUNTIME_DIR` or `TMPDIR`; Android has no shared directory, so `lock_dir()`, `LockDir::Shared` and `WriteLock::acquire` are not compiled there and the app passes its own directory as `LockDir::Supplied`.
- Spec tests (`tests/spec_*_tests.rs`) name the rule they check; one failing on a known deviation is `#[ignore = "RTM-NN: …"]` with the fixing issue, whose fix removes it.
