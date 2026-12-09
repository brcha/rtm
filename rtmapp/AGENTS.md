# AGENTS.md — rtmapp (egui desktop app)

## What This Component Is

The egui/eframe desktop app for the Todo.txt manager. Targets GNU/Linux, macOS and Windows.

It replaced the app of the same name of versions up to 0.1.3, keeping its look, its features and
its config file. Until RTM-39 it was developed as `rtmgui`. The earlier app's sources are gone;
comments that refer to them name commit `5076649`, the last commit that had them.

Done: window shell in the Inter-based theme, config loading, "Load File" through a native dialog and
the item list (RTM-34); logging of file dialog failures (RTM-42); filters, sorting, quick-add and
complete/uncomplete (RTM-35); the edit dialog (RTM-36) and its calendar date picker (RTM-40); the Nix
package and dev shells (RTM-37); the cut-over (RTM-39); the app icon (RTM-46); the MSI, deb and
AppImage (RTM-38); deleting from the edit dialog (RTM-24); the macOS bundle and dmg (RTM-11); sync
through Git or Pijul (RTM-64), in the background since RTM-20, with the check for a dirty or
untracked todo.txt on open (RTM-70); "New File" (RTM-55); file dialogs that do not block the UI
(RTM-65); UI tests with `egui_kittest` (RTM-86); the list of files in the config (RTM-124) and the
per-file state with its own error line (RTM-125) and sync with one worker per repository, the
check on open included (RTM-126), the open files as tabs (RTM-127) and moving an item to another
open file (RTM-128), for several open files (RTM-66); the title bar's menu and the Settings dialog
(RTM-134); the projects and contexts in the sidebar (RTM-120) and filtering by them (RTM-121),
also from a tag clicked in an item row (RTM-150); links in item text (RTM-193); New File and Load
File buttons on the page while no file is open (RTM-179); archiving done items, from the menu and
daily; the About dialog.

---

## Architecture / Structure

```
rtmapp/
├── Cargo.toml              ← Member of the root workspace; also the deb description (cargo-deb)
├── build.rs                ← Embeds the icon and version information in rtmapp.exe (Windows targets)
├── wix/main.wxs            ← The MSI (cargo-wix, WiX v3), see Packaging
├── assets/
│   ├── fonts/              ← Inter Regular and SemiBold (OTF) and the licence
│   ├── icons/              ← App icon: SVG masters and the files generated from them (see App icon)
│   ├── Info.plist          ← macOS bundle metadata (scripts/build-macos.sh)
│   └── rtmapp.desktop      ← XDG desktop entry (Nix package, deb and AppImage)
└── src/
    ├── main.rs             ← `rtmapp mcp`, else window options and eframe::run_native
    ├── about.rs            ← About dialog: the app's name, its version and links
    ├── archive.rs          ← A file's archive settings: the form (`ArchiveForm`) and the modal
    ├── app.rs              ← App state (`App`, and `OpenFile` per open todo.txt), panels, the
    │                         title bar's menu and shortcuts, the tab strip, New File and Load
    │                         File, closing and switching files, filters, the sidebar's
    │                         projects and contexts,
    │                         quick-add, complete/uncomplete, saving an edit, deleting,
    │                         archiving
    ├── calendar.rs         ← Date field with the calendar popup (`date_field`), week start
    ├── config.rs           ← AppConfig and rtm/config.toml
    ├── edit.rs             ← Edit dialog: the form (`EditForm`, validation in `apply`) and the modal
    ├── list.rs             ← Filtering and sorting (`visible`), item rows (`RowAction`) and
    │                         their clickable tags and links
    ├── mcp.rs              ← `rtmapp mcp`: the MCP server on the configured files
    ├── settings.rs         ← Settings dialog: the form (`SettingsForm`) and the modal
    ├── sync.rs             ← Sync through the file's repository: `find`, the worker thread
    ├── theme.rs            ← Palettes, fonts, egui styling
    ├── update.rs           ← The update check (`UpdateCheck`) and its notice's release (`Notice`)
    └── tests/              ← Unit tests, one file per source file and topic
```

---

## Key Dependencies

| Crate               | Purpose                                            |
|---------------------|----------------------------------------------------|
| eframe 0.37         | Window, event loop, egui integration               |
| todotxt (path)      | Parsing, serialization, `TodoLibrary`              |
| rtmsync (path)      | Commit, pull and push through Git or Pijul         |
| rtmmcp (path)       | The MCP server of `rtmapp mcp`                     |
| rfd 0.18            | Native file dialog (`xdg-portal` backend on Linux) |
| serde, toml 1       | Config file                                        |
| dirs 7              | OS config directory                                |
| chrono              | Dates (same as the core library)                   |
| pollster 1          | Waits for `rfd`'s async file dialog on its thread  |
| env_logger 0.11     | Logs to stderr (`rfd`'s file dialog errors)        |
| sys-locale 0.3      | The OS locale, for the calendar's week start       |
| icu_calendar 2.4    | CLDR first day of the week for a locale            |
| icu_locale_core 2.4 | Parses the locale for `icu_calendar`               |
| windows-sys 0.61    | Windows only: the taskbar ID (eframe's version)    |
| rtmupdate (path)    | The update check; optional, feature `update-check` |
| log 0.4             | Logs a failed update check (through env_logger)    |
| egui_kittest 0.37   | Dev-dependency: the UI tests (see Conventions)     |

---

## Conventions

- **Rust edition:** 2024. Async only where a library needs it (root `AGENTS.md`): the file
  dialogs (RTM-65) are `rfd::AsyncFileDialog` futures, each awaited with `pollster::block_on` on a
  thread of its own (see File dialog), and `rtmapp mcp` runs `rmcp` on the tokio runtime of
  `rtmmcp::serve`. The UI and sync code are synchronous.
- **Identity:** crate, binary, Nix package and eframe app name are `rtmapp`. The app name is also the
  Wayland app id and the X11 `WM_CLASS`, so it must match the desktop entry's file name and its
  `StartupWMClass`; `Exec=rtmapp` and `Icon=rtmapp` match the binary and the installed icons, and
  `CFBundleExecutable` in `assets/Info.plist` matches the binary (the macOS bundle does not start
  otherwise). Keep them all in agreement.
- **Config:** `rtm/config.toml` under `dirs::config_dir()`. The schema is the one versions up to 0.1.3
  wrote, so existing users' settings carry over: do not rename fields or change defaults
  (`#[serde(default)]` on `AppConfig`). The file is written after a successful file load (or creation), a tab
  closed, clicked or renamed, a filter change or Save in the Settings dialog, never at startup. It is replaced atomically
  (`todotxt::write_atomic`); a symlinked `config.toml` keeps its link.
  A missing file gives the defaults. A file that exists but cannot be read or parsed
  (`AppConfig::load` returns the error) also gives the defaults for the run, but `App::config_error`
  shows the error on the app line and `save_config` writes nothing until the app restarts with the
  file fixed, so the saved session is never replaced by the defaults. Nothing in the UI overwrites
  it. Defaults live in a manual `impl Default` (since RTM-64, so `sync` can
  default to true): a new field gets its default there. Keys added for sync: `sync` (default true;
  false turns off commits as well as pulls and pushes) and, until RTM-124, a top-level `vcs`.
  `sync_interval_minutes` (RTM-20, default 10; 0 turns the timer off) sets the background sync.
  Keys added for the update check (RTM-138): `check_for_updates` (default true) and
  `update_channel` (`"stable"` or `"beta"`, default `"stable"`; anything else counts as stable,
  `AppConfig::beta`). Keys added for the sidebar (RTM-120): `projects_collapsed` and
  `contexts_collapsed` (default false). Keys added for archiving: `auto_archive` (default
  false) and `archive_older_than_days` (default 30).
  - **The file list (RTM-124, epic RTM-66):** `[[files]]` tables, the saved session, written last
    (after the plain keys). Each has `path`, an optional `name` (the tab label, set by hand) and an
    optional `vcs` (`"git"` or `"pijul"`, any case, the answer when the file's directory has both;
    anything else means ask), and optional `auto_archive` and `archive_older_than_days`, the
    file's own archive settings (see Archiving). `file_name` stays and names the active file, so an older rtmapp still
    opens it. Opening a file adds its entry (`add_file`), closing its tab removes it
    (`remove_file`), and clicking a tab makes it `file_name` (`set_active`).
  - **Migration**, in `AppConfig::load`, in memory only (written with the next save): entries
    without a `path` are dropped, `file_name` gets an entry when it has none, and a top-level `vcs`
    moves into that entry (an older version wrote it for `file_name`, so it replaces the entry's
    choice) and is never written again. An older rtmapp drops `[[files]]` when it saves; the
    migration rebuilds the active entry from `file_name`. At startup, when a loaded file's
    resolved path differs from its entry's (a symlinked directory, `..`), the entry, and
    `file_name` when it names it, take the resolved path in memory (`rename`), since entries are
    looked up by the loaded file's path.
  - **Symlinked files are refused:** `load_library` calls `todotxt::refuse_symlink` before it
    resolves the path, so a file that is itself a symbolic link is never opened: an entry shows
    the message in its tab, a file picked in the open dialog shows it on the error line, and
    `create_file` refuses a link named in the save dialog before `File::create` would write
    through it. Opening the target then loads it into the entry's tab (`resolves_to` matches the
    link's resolved path), which takes the target's path. The message comes from `todotxt`, which
    has no `plain_path`, so on Windows its target is in the verbatim form.
  - **Plain Windows paths (RTM-217):** paths are resolved with `canonicalize`, which on Windows
    returns the verbatim form (`\\?\C:\…`, `\\?\UNC\server\share\…`), then converted to the plain
    one (`config::plain_path`, through `app::resolve`) everywhere the app resolves a path, so the
    sidebar, tooltips, error lines, the config and `rtmapp mcp` show `C:\…` and `\\server\share\…`.
    A path whose plain form would name another file (a `.` or `..` component, a name ending in a
    dot or space, a device name such as `CON`) keeps the verbatim form. `migrate` converts the
    verbatim paths earlier versions saved and drops an entry that then repeats an earlier one.
- **egui 0.37 API:** `eframe::App::ui` (not `update`) and `egui::Panel` (not `SidePanel` and
  `TopBottomPanel`). A label inside `ui.horizontal` does not wrap unless `wrap_mode(TextWrapMode::Wrap)`
  is set. A `Popup` shown from inside a `Modal` must be made a sublayer of the modal's layer
  (`ctx.set_sublayer`), or a click in the dialog draws the dialog over it. `Sense::click()` includes
  `FOCUSABLE`: hit areas inside a popup use `Sense::CLICK`, so Tab does not walk into them.
  A popup closes itself only on a pointer click or Escape, so an entry picked in a popup calls
  `ui.close()`.
- **Look:** see "Look" below.
- **Filtering and sorting** (`list::visible`): "Show future items" goes by `TodoItem::is_future`:
  an item is shown once its threshold date (`t:`) or its due date is today or earlier, and is a
  future item only while every date it has is after today. Sorting puts items without a due date
  first, then dated items earliest first (`reverse_sort`: latest first), with priority as the
  tie-break (none last). A test checks the filters against a predicate written out separately, for
  every flag combination, on items without `t:`; other tests cover `t:`.
- **Projects and contexts (RTM-120, epic RTM-118):** the sidebar shows the shown tab's
  `TodoLibrary::projects` and `contexts` below the view checkboxes (`App::tags`, `tag_section`):
  a collapsing header per section ("Projects", "Contexts") and a row per tag, in the list's
  project or context colour, with its open-item count at the right; the order, case merging and
  counts come from `todotxt` (see `todotxt/AGENTS.md`), so they match `rtmcli projects`. A tag
  that no open item carries is left out, which `rtmcli projects` does not do, unless "Show
  completed items" is checked (the list then shows its done items) or the tag is selected (so
  completing an item never changes the filter); such a row is muted. An empty section says "No
  projects" / "No contexts"; no sections while no file is shown or its tab is not loaded. Drawn each frame from the library, so they follow
  every change, reload and tab switch. A click on a header flips `projects_collapsed` /
  `contexts_collapsed` and saves the config, like the view checkboxes. The `Total items` footer is
  laid out first (bottom-up) and the sections scroll above it.
  - **Filtering (RTM-121):** each tag is a selectable button; a click toggles it in the shown
    file's selection (`OpenFile::projects` / `contexts`, per tab, for the run, never saved).
    `tabs_and_page` keeps only the items of `list::visible` that carry every selected tag
    (`TodoItem::matches`), so the view checkboxes still apply and `visible` itself does not
    change. "Clear filter (N)" above the Projects section, shown while tags are selected, empties
    the selection. A selected tag no longer in the file (deleted, or removed by a pull) leaves the
    selection when the sidebar is drawn. Tag names compare case-insensitively (`same_tag`). The
    counts do not follow the selection.
  - **Row tags (RTM-150):** a click on a `+project` or `@context` in an item row toggles it in
    the same selection (`RowAction::Project` / `Context`); a click on the rest of the text still
    opens the edit dialog. The row text stays one label: `list::show` lays it out with
    `Label::layout_in_ui`, sets its AccessKit text and paints it, as `Label::ui` does, and
    `row_job` returns each tag's characters (`TagSpan`, without the space before it). The pointer
    hits a tag only on its glyphs (`glyph_rects`, from `Galley::pos_from_cursor`), so the empty
    space after a short wrapped line still edits. The hovered tag is underlined (painted, since
    `LayoutJob` merges a tag with the space before it into one section); tags in the selection
    are bold in every row.
  - **Links (RTM-193):** URLs in an item's description words (`list::links`) are spans of the same
    label (`RowTag::Link`, holding the URL), in the palette's `link`
    colour (a purple apart from the project blue and the recurrence colour) and always underlined (`TextFormat::underline`).
    A click on one hands it to the OS (`ctx.open_url`) and returns no `RowAction`; the file never
    changes. Only description words are searched (`WordKind::Word`), so a `+project` or
    `@context` is never a link, while URLs and unknown `key:value` words are. Schemes:
    `http://`, `https://`, `mailto:`, in any case; not `file://` (a shared file could hand a
    local program to the OS) and not bare `www.` hosts. A link starts at the scheme at the start
    of a word or after a character that is not an ASCII letter or digit (`url:https://…` links
    the URL, not the key) and ends with the word, less trailing `. , : ; ! ? ' " * _ ~ ] >`, and
    a trailing `)` only while it has more `)` than `(` (GitHub's autolink rule). Detection stays
    in rtmapp: rtmcli prints plain text, which terminals link themselves, and the MCP server
    returns lines as they are. The links are not AccessKit nodes of their own, as for tags.
- **Item rows** show the visible items in that order. Each row's text is the priority (`(A)`, also
  for a done item's `pri:A`) followed by the words of the line after its head, as written
  (`TodoItem::words`): projects, contexts, `due:`, `rec:` and `t:` stay where they stand, in their
  own colours and sizes, and nothing is regrouped. The `x`, the completion and creation dates and
  the `uuid:`/`sub:` tags are not shown. `RowTag` carries the clicked project, context or URL
  itself, since the order on screen need not match `TodoItem::projects`. A done item is struck
  through entirely, as the CSS did. Tags keep their spelling from the file (`rec:+m` is not shown as `rec:+1m`).
  The painted checkbox has a hit area larger than its 14 px box, so the row layout stays as the CSS had
  it. Rows report the clicked item's index in the file, never its position in the filtered list.
- **Mutations** call `TodoLibrary` methods and save at once: add is `add_item` (which sets a
  creation date when the item has none) then `save`, after the add row's line parses and passes
  `check_dates` (otherwise the app error line says why and the input stays); uncomplete is
  `uncomplete_item` then `save`; complete is `complete_item` (which appends the next occurrence of a
  recurring item) then `save`; delete is `remove_item` (which also removes the item's sub-items)
  then `save`. Errors go to the error lines above the list, not to a dialog; the quick-add input
  is cleared only after a successful save. Every save replaces the whole file atomically (`todotxt::write_atomic`), but each line is
  written as read except for what changed (`todotxt/AGENTS.md`); a new or edited recurrence goes
  through `Display`, so it is written with its count (`rec:1w`).
- **Open files and error lines (RTM-125, epic RTM-66):** what belongs to one todo.txt lives in
  `OpenFile` (its path and tab name, its library, pending changes, the sync questions, the edit
  dialog's `edited`, `deleting` and `stale`, and its error line); `App` holds `files` and `active`,
  the path of the file shown (see Tabs). Each file also keeps the repository it syncs through (`repo`) and why
  it does not sync (`not_syncing`). Two error lines, the app's above the file's, each shown when set:
  - **the file line** (`OpenFile::error`): the configured file failing to load at startup, a
    conflict, "Don't open", a failed write, commit or reload, changes a pull dropped. Cleared by a
    successful change or by loading the file again. A failed write keeps its changes pending:
    the next flush that succeeds writes them (the next change, closing the tab, quitting), and
    the tab refuses to close while they are pending.
  - **the app line** (`App::error`): a config save, a New File or Load File that failed, "Please
    load a file first", an unparsable quick-add. Cleared by a successful config save or change.
    Above it, a config file that could not be read (`App::config_error`), which nothing clears.
  So a file message stays when a filter changes, and a config or input error no longer hides it.
- **Tabs (RTM-127, epic RTM-66):** every `[[files]]` entry opens at startup (`open_session`), in
  order, and the one `file_name` names is shown, else the first. A file that fails to load (missing,
  unreadable) keeps its tab with the error in its file line; two entries resolving to one file open
  it once. Each `OpenFile` keeps its entry's `path` (resolved once loaded, in the plain Windows
  form) and `name` (the entry's, else the file name), so an unloaded file keeps its tab; only
  loaded files are placed, checked or
  synced (`loaded_path`). `App::active` is that path (`Option<PathBuf>`, none when no file is open),
  never an index, so removing a tab cannot shift it onto another file; tab actions carry the path
  too (`TabAction`).
  - **The strip** (`App::tab_strip`, scrolling sideways when full, and to the shown tab when
    another file is shown: `scroll_to_once`) stands on the page of the shown file
    (`App::tabs_and_page`: a bordered panel holding the error lines, the add row and the list).
    Each tab is painted (`tab`, AccessKit role `Tab`, selected when shown): the shown one has the
    page's fill and border, and the page's top border is covered under it, so it opens into the
    page; the others have a faint fill, stronger under the pointer. The name is bold on the shown
    tab and in the error colour while the file line is set; the path (and error) shows on hover.
    The close cross (`theme::close_button`, named "Close <name>") is drawn only while the pointer
    is over its tab or it has focus. At the end a painted `+` (`theme::add_button`, "Open a file")
    opens New File… and Load File…, the menu's entries.
  - **Renaming (RTM-151):** a right click on a tab opens its context menu (`response.context_menu`
    in `tab`; new entries go there): "Rename tab" and "Archive Settings…" (see Archiving). Rename tab
    turns the label into a text field
    (`App::renaming`: the path and the text typed) holding the name, all selected, with the file
    name as its hint. Enter or a click elsewhere keeps it, Escape cancels; Escape also ends the
    field's focus, so `tab` checks it before treating the lost focus as Enter. The strip reports
    the end apart from the click (`TabStrip::rename`, applied first in `tabs_and_page`), since a
    click on another tab ends the edit in the same frame. `rename_tab` trims the name, labels the
    tab and stores it as the entry's `name` (`AppConfig::set_name`), then writes the config; an
    empty name gives back the file name and clears `name`; an unchanged label writes nothing (so
    keeping the file name does not store it as a name). The file itself is not touched.
    RTM-112's command-line session is to show no tabs, so it has no rename.
  - **Opening** (`open_file`): a file already open shows its tab; one whose tab is not loaded (it
    failed at startup, or a conflict or "Don't open" closed it) is loaded into that tab, which is
    the "load the file again" the file lines ask for; any other file gets a new tab and entry.
  - **Closing** (`close`) asks first (`close_question`, a modal: "Close tab" or Cancel; Escape and
    the backdrop cancel), since a stray click on the cross closed a tab. It is disabled
    (`can_close`) while the edit dialog is open, while the file's check on open runs and while its
    repository has a job outstanding, and so is the question's Close tab. Pending changes are
    written and committed first (a failed write keeps the tab). The tab to its right is shown next,
    else the one to its left; closing the last tab leaves no file open and the start page.
  - **The start page (RTM-179):** while no file is open (first start, or every tab closed), the
    page shows a line and two buttons side by side (`start_page`): New File in the Add button's
    green, Load File in the primary blue, disabled while a file dialog is open; a click goes to
    `menu_action` as `Clicked::Menu`. A tab whose file failed to load counts as open: it keeps a
    hint pointing at the menu under its file line, and no buttons. The quick-add input and Add are
    disabled whenever no loaded file is shown, in both cases.
  - **Switching** (`switch`, a click on a tab) saves the file as `file_name`. A file in the
    background with a Git-or-Pijul or outside-changes question is brought to the front
    (`show_question`, in `logic`, one at a time in tab order, while no modal is open), without
    writing the config: checks finish a few frames after startup.
  - Settings' change of `sync` reconnects every open file (`connect_all`).
- **Menu and shortcuts (RTM-134):** a painted ☰ button (`theme::menu_button`, accessible name
  "Menu"; Inter has no such glyph) at the left of the title bar opens an `egui::Popup::menu` with
  New File…, Load File…, Archive Done Items (no shortcut; enabled while a loaded file is shown,
  see Archiving), Settings…, About (no shortcut; see About dialog) and Quit, the others showing
  their shortcuts: Ctrl+N, Ctrl+O, Ctrl+, and Ctrl+Q (Cmd on macOS, `Modifiers::COMMAND`). The
  shortcuts are inactive while a modal is open (`App::modal_open`). New File and Load File are
  disabled while a file dialog is open.
  Quit sends `ViewportCommand::Close`, so `on_exit` runs as when the window is closed. On macOS,
  winit's own app menu also has Quit (Cmd+Q) through `terminate:`; RTM-140 checks that it reaches
  `on_exit` too. A menu entry's accessible name ends in its shortcut text, which differs on macOS,
  so the UI tests match only its start (`entry` in `app_ui_tests.rs`).
- **Update check** (`update.rs`, RTM-138, epic RTM-130):
  - `UpdateCheck` runs `rtmupdate::check_at` 3 s after start and then every 24 h, each time on a
    thread of its own that sends the answer over `mpsc` and asks for a repaint. `logic` takes the
    answer (`results`) and starts a due check (`tick`, which also asks for a repaint when the next
    one is due, so the timer runs in a hidden window).
  - What is sent is rtmupdate's anonymous GET (see `rtmupdate/AGENTS.md`). A newer release becomes
    the notice; an up-to-date answer removes it; a failure, an unknown file included, is only
    logged (`log::warn!`, visible with `RUST_LOG=warn`). A release whose page is not `https://` is
    such a failure: Download hands the URL to the OS, which would open a local file or another
    app's link as readily.
  - The notice is a top panel under the header, above the sidebar and the tabs: "Rusty Todo.txt
    Manager <version> is available", **Download** (`ctx.open_url` with the release's post; the
    notice stays) and a close button, which hides it for the rest of the run (`dismissed`). It is
    the same for every package: no download or install.
  - Settings' "Check for updates" and its channel (Stable, Beta): saving a change calls
    `UpdateCheck::set`, which drops a running check (so an answer for the old channel never
    shows), removes the notice, and checks at once when the check is on.
  - The release list's URL is resolved once in `App::new` (`update::url()`, which is
    `rtmupdate::url()`: `RTM_UPDATE_URL` or the site) and passed to `with_config`, so the UI
    tests, which share one process, use a local server or a closed port instead of setting the
    variable.
  - The default cargo feature `update-check` pulls in `rtmupdate`. Without it (the Nix package,
    `--no-default-features`), the check is never enabled and the Settings dialog has no update
    controls; the config keys keep their values. `cargo test -p rtmapp --no-default-features`
    runs that build's tests.
- **Settings dialog** (`settings.rs`, RTM-134): the update check's controls (see Update check
  above), the archive settings (`auto_archive` and its age, a `DragValue` from 0 to 3650 days kept
  the same way; see Archiving) and the app-wide sync settings, `sync` and `sync_interval_minutes` (a `DragValue` from 0
  to 1440 that keeps a larger value from `config.toml` until it is edited). Save writes the config at once. A new interval takes effect at
  once (`tick` reads it); a change of `sync` sets `reconnect`, and `reconnect_when_idle`, called in
  `logic`, runs `connect` once no job is outstanding, so a running job's result is not lost and the
  pending changes are written first. The Git-or-Pijul choice is per file (RTM-124) and is not in
  the dialog: it stays the question asked on open. Escape and the backdrop cancel, as in the edit
  dialog.
- **About dialog** (`about.rs`): the app's name, `Version <CARGO_PKG_VERSION>` (what users give in
  a problem report), and links (`egui::Hyperlink`, in the palette's `link` colour) to the website,
  its "Report a problem" page and the MIT licence page the website's footer uses. Close, Escape
  and the backdrop close it.
- **Edit dialog** (`edit.rs`): a click on an item's text opens it, filled from the item; Save (or
  Enter in a field) writes it, then `save`. The top field, Line, holds the item's line as in the
  file, priority, creation date and tags in their written order, less its `uuid:` and `sub:` tags
  (they link sub-items; Save puts them back, at the end of the line). The line and the fields
  below stay in sync in both directions (`EditForm::sync`, once a frame and before Save, against a
  snapshot of the last sync): a field changed since is written into the line through
  `todotxt`'s in-place printing (a project or context added is appended, one removed goes from
  wherever it stands, a date, recurrence or priority is replaced in place), unless it does not
  parse yet (a date half typed), which leaves the line alone; when the line was edited, the
  fields not changed since are filled from it, so a tag typed anywhere in the line shows in its
  field at once (a `due:` once its date reads as one). Save takes the line as typed, so a project
  or context stays where it was typed. It refuses an empty description, a leading `x` (complete
  with the checkbox, which creates a recurring item's next occurrence), a typed `uuid:` or `sub:`
  tag, and a line that would read back as a different item. A Save that changes nothing leaves the
  line byte for byte. A done item opens read-only: the line and the fields are disabled and Save
  is hidden; Delete and Move to still work. The priority dropdown offers A to Z; an invalid
  date or recurrence, or a threshold after the due date (`check_dates`, shown as `Dates: …`), keeps
  the dialog open with a message and writes nothing; one leading `+` or `@` on a project or context
  name is stripped, and a name with whitespace is refused, since it would split into several words
  on reload. Dates must be exactly `YYYY-MM-DD` (`todotxt::strict_date`). Escape and a click
  outside the dialog cancel. **Delete** (RTM-24): a trash button
  at the left of the button row, opposite Cancel/Save, asks inline. The question gets its own line above
  the row ("Delete this item?", or "… and N sub-items?" with the count from `remove_item` on a copy
  of the library, since `uuid`/`sub` are not shown anywhere), and Delete (red) and Keep replace the
  trash button; Keep goes back, Escape or the backdrop cancel the whole dialog. **Move to**
  (RTM-128), beside the trash button and shown only when another file is open and loaded, lists
  those files by tab name (a `Popup` made a sublayer of the dialog); picking one asks inline the
  same way ("Move this item to Work?", or "… and N sub-items to Work?"), with Move and Keep. Move
  applies the dialog's edits as Save does, then moves the item (see "Moving an item" under Sync).
- **Calendar** (`calendar.rs`): Due Date and Threshold are text fields (typing still works, as
  flatpickr's `allowInput` did) with a popup drawn at the sizes of the flatpickr popup of versions up
  to 0.1.3 (`rtmapp/src/assets/flatpickr.min.css` at `5076649`). It opens on a click or focus and closes on
  a pick, Clear, Escape, Tab or a click outside. Escape and a click elsewhere in the dialog close only
  the calendar; a click on the backdrop still cancels the dialog (egui's `Modal` does not hold that
  back for open popups, as with the priority dropdown). **Deliberate differences from flatpickr:** dark
  theme from the app's dark palette (flatpickr is light only); a Clear button; the week starts on the
  locale's first day, not always Sunday; month arrows instead of the month dropdown; the mouse wheel
  over the year steps it (touchpad scrolling is gathered into whole notches); names stay English; no
  keyboard navigation of the day grid.
- **Week start:** the locale is `LC_ALL`, then `LC_TIME`, then `LANG` when set (`#[cfg(unix)]`, so this
  includes macOS started from a terminal), otherwise `sys-locale` (Windows, and macOS started from
  Finder); `icu_calendar`'s CLDR week data gives the first day for it. `C`, `POSIX`, an empty or
  unparsable locale start on Sunday. The explicit "first day of week" setting of macOS and Windows is
  not read yet (RTM-44).
- **Windows:** release builds use the `windows` subsystem (`#![cfg_attr(...)]` in `main.rs`), so no
  console window opens behind the GUI. The window opens centred at 900 × 650.
  Before it opens, `main.rs` sets the AppUserModelID `com.brcha.rtm` (`windows-sys`, the version eframe
  uses), the one on the MSI shortcuts, so the taskbar groups the window with them and with old pins.
- **`rtmapp mcp` (RTM-116)** serves the files of the config (`mcp.rs`) to an MCP client over stdin
  and stdout (`rtmmcp::serve`, see `rtmmcp/AGENTS.md`), whether or not the app is running.
  `main` checks for it first, before the logger, the AppUserModelID and eframe: no window opens and
  nothing else writes to stdout. Every `[[files]]` entry is served, `file_name`'s first as the
  default, with its tab name, its Git-or-Pijul choice (`sync::chosen`) and the config's `sync`. The
  config is read again at every tool call (it is small), so files added or renamed in the app reach
  the client without a restart; a config with no files, or one that cannot be read or parsed, gives
  the client an error. On Windows the
  release build's `windows` subsystem still uses the stdin and stdout pipes the client passes
  (the Release workflow checks it on the MSI, see `doc/release-process.md`).
  Tests: `tests/mcp_sources_tests.rs`.
- **Sync (RTM-64, background since RTM-20)** follows the rules of `rtmsync::check`, as rtmcli does (`sync::place`, then `sync::check`): `sync = false`,
  no repository or an ignored file → no sync and no commits; both Git and Pijul → the Git-or-Pijul
  dialog (or "Don't sync", which asks again next time); a conflicted repository (`is_conflicted`) →
  the file is not opened and the file's error line says to resolve it by hand; a failed check (e.g. `git`
  missing) → "Not syncing: …" in the header; no remote → commit only.
  - **The check on open (RTM-70)**, the RTM-57 table in `rtmsync/AGENTS.md`, in two parts since
    RTM-126. `place` runs no executables and stays on the UI thread: sync off or no repository →
    no sync, both VCSs and no choice for the file → the Git-or-Pijul question, otherwise the
    repository's directory and VCS. The file is then assigned to that repository (so its syncs list
    it) and `check` runs as a `Check` job on the repository's worker, so it never meets a pull of
    the same repository half-way and never blocks the window. Until its `Checked` result arrives the
    file is `checking`: the header shows "Checking…", and changes stay in `pending`, unwritten, as a
    write would look like an outside change. A sync queued before the file joined did not list it,
    so the file is read again when the result arrives (`OpenFile::reload`, redoing its pending
    changes). `check` maps `rtmsync::check` (with `commit_changes` on, as the app asks; the VCS
    from `place` is its choice) to `Found`: `Found::Ask(repo, question)` for a modified or
    untracked file; nothing is committed until `App::answer`, and a change made meanwhile is written
    but not committed. A modal (`sync_question`) asks. Modified: "Commit them" commits `rtm:
    commit outside changes` and syncs, "Don't open" closes the file with a "commit or revert by hand"
    error. Untracked: "Add it" commits `rtm: track <name>` (which adds it) and syncs, "Not now" opens
    it without sync, asked again next time. An untracked file in a conflicted repository opens
    without sync and without asking. A missing file keeps the old rule (tracked files sync), as in
    rtmcli: its state cannot be told reliably.
  - **One worker thread per repository (RTM-126)** (`sync::Worker`, held with its sync line and
    timer in `App::repos` as a `RepoSync`) runs every git or pijul call of that repository, for all
    its open files: `Commit { files, message }` (local, one commit through `Vcs::commit_files`,
    the todo file first), `ArchiveState` (see Archiving) and `Sync(files)` (pull, then push, then a
    conflict check of each listed file, since Pijul writes markers into files) jobs, a result per
    job (`Done`), and `ctx.request_repaint()` after each, so results arrive without input. At most
    one `Sync` waits in the queue. A repository is keyed by its directory (`rtmsync::root`) and
    VCS: the Git-or-Pijul choice is per file (RTM-124), so two files in a directory holding both
    may need two workers. A file is assigned to its repository when it opens (a worker starts for
    the first file of a repository, its remote recorded by the first check that finds one) and
    leaves when its tab is closed, its repository has a conflict, or its check or answer means no
    sync; a repository no file uses any more stops. Closing the last tab of a repository with a
    remote queues one more sync; the worker moves to `App::closing` until it is done, and exit
    waits for it as for the open repositories.
  - **When it syncs:** after a file is opened (after the answer, when the check on open asks), every
    `sync_interval_minutes` since that repository's last sync was asked for, on the header's **Sync
    now** button (shown when a repository has a remote, disabled while all of those sync; it syncs
    every repository) and on exit. The timer and the results run in `App::logic`, which eframe also calls
    while the window is minimized or hidden; `request_repaint_after` wakes it when a sync is due.
  - **Editing never waits.** Each mutation is a `Change` (add, toggle, edit, delete) applied to the
    list at once and kept in its file's `pending` until written. A change keeps its item's index,
    so a click on the second of two identical lines changes that line. `flush` writes a file and queues one
    `Commit` only while its repository's worker is idle (`Worker::busy`: jobs sent whose result was
    not handled yet, so a pull whose reload has not happened still counts); changes made during a
    job wait in memory and make one commit (`rtm: N changes`, one line each). Messages name the
    item's description only (`rtm: complete Pay bill`). Sync now is disabled while every
    repository with a remote syncs, a tab's close button while its file's repository has a job
    outstanding; nothing else. New File and Load File no longer wait for jobs (until RTM-127 they
    replaced the shown file); adding a tab leaves the other files alone.
  - **A pull that changed files** (also one whose push then failed: `NotSynced { changed }`)
    reloads each of them and redoes its `pending` on it, finding each item at the index it had
    when it is still there, else by equality (with two identical lines, the first; `find_item`);
    a change whose item the pull changed or removed is dropped and named in the file's error line.
    The edit dialog's item (kept
    in `edited`) is then found again the same way, from `form.index`; if it is gone, or what
    deleting or moving it would take changed, `stale` makes Save, Delete and Move refuse. The header
    shows the shown file's repository: "Syncing…", or "Not synced: …" (git's first line; the rest
    on hover) after a failed pull or push; for a file outside any repository, why it does not sync.
  - **Changes made by another program** (RTM-142: the MCP server, rtmcli, an editor) are read
    the same way. Each `OpenFile` keeps the file's modification time and size after the app's own
    last load or write (`seen`, set in `OpenFile::loaded`, `OpenFile::flush` and
    `OpenFile::reload`); different values mean someone else wrote it (`changed_on_disk`). Before
    a write, `OpenFile::flush` reloads such a file and redoes the pending changes on it, so the app
    never writes over them; when that read fails, or the file changed again during it (the state
    is taken before the read), the changes stay pending and nothing is written. While the window shows (not minimized or occluded), `watch_files`
    checks every open file every 2 s (`DISK_CHECK`) and when the window gains the focus, and
    reloads the changed ones (`reload_changed`), except while their repository has a job
    outstanding (its result may reload them) or their check on open runs. A missing or unreadable
    file counts as unchanged; the next load or write reports it.
    A **synced** file that changed is not simply reloaded: the check on open runs again
    (`OpenFile::recheck`, unless the outside-changes question is already open), and its result
    reloads it as on open. A change already committed (rtmcli and the MCP server commit theirs)
    reloads and syncs; an edit nobody committed (an editor, `--no-sync`) brings up the RTM-57
    question ("Commit them" / "Don't open") before the app's next commit could take it. The
    app's pending changes wait for the check, then are redone on the file. The check job takes
    `todotxt::WriteLock` on the worker thread (`rtmsync::lock_target`), so another rtm process
    caught between its save and its commit is waited for instead of being asked about. A tab whose
    changes are still pending (waiting for that check, for a file that could not be read, or
    after a failed write) refuses to close, so they are not lost with it.
  - **The write lock** (`todotxt::WriteLock` on `rtmsync::lock_target(file)`, the repository's
    directory, else the file; RTM-142) is shared with rtmcli and the MCP server. `OpenFile::flush`
    takes it first, then checks for outside changes, then saves: never the other way round, or
    another process could save in between. The UI thread never waits for it (another process may
    hold it for a whole pull): `try_lock_briefly` tries for about 10 ms (a lock just released can
    look held while another thread's child process, git, still has the lock file open until it
    runs), and when it is held the changes stay pending (`locked_out`, the time of the next
    attempt) and are tried again every 200 ms (`LOCK_RETRY`), not on every frame. The lock goes
    with the `Commit` job and the worker releases it after the commit; without a commit queued
    (no repository, the outside-changes question open, a recheck queued instead) it is released
    at the end of `flush`. The worker takes it itself, blocking on its own thread, around every
    `Sync` and `Check` and a `Commit` that brought none (the answers to the outside-changes and
    untracked questions). It waits for a lock the UI holds only until `flush` returns (a recheck
    queued from it): the UI writes only while the worker is idle, and hands its lock to the
    commit it queues. The periodic reload takes the lock too, briefly, and skips a file whose
    lock is held, so it never reads one half-written. On exit (`write_through_lock`), a held lock
    is waited for up to `SAVE_TIMEOUT`, then the changes are written without it rather than lost.
  - **A conflict from a job closes every open file of that repository**, as on open: a reload would
    read the markers as items. Each keeps its place among the open files, and its error line counts
    the pending changes that could not be saved; the repository's worker stops.
  - **Moving an item (RTM-128)** is two linked changes with one id (`App::move_item`): the target
    gets `Change::MoveIn` (the edited item and its sub-items, appended as they are, without the
    creation date `add_item` would give them; `rtm: move <description> from <tab>`), the source
    `Change::MoveOut` (the original item and its sub-items, removed as `Delete` does; `rtm: move
    <description> to <tab>`). Both name the other file by its tab label. The target is written first: a source
    whose `MoveOut` is not yet in `App::delivered` (the moves written to their targets, kept on
    `App` so closing the target cannot lose them) is not written at all, and cannot be closed.
    `App::flush` repeats its pass when a target was written, so a source listed first is freed in
    the same flush. A target whose write fails keeps its half pending, and the source waits for
    it. When the target's half is lost (a conflict or "Don't open" closes the target),
    `restore_lost_moves` turns the `MoveOut` into an edit with the dialog's
    changes and reads the source again: the item stays, edited, and the file line says the move
    failed. A pull that changes the item before the source is written leaves it in both files: a
    duplicate, never a loss. A pull that changes it, or what moves with it, while the move question
    is open makes Move refuse, as for Delete. Comments (RTM-4) do not move yet.
  - **On exit** (`on_exit`, eframe's wgpu build, `finish_jobs`): outstanding results are handled as
    in `logic`, pending changes are written and committed, and a last sync of every repository runs,
    within 5 s. When changes are waiting behind a running job, the repositories get up to
    `SAVE_TIMEOUT` (125 s, a pull and a push timeout, counted once for all of them; their workers
    run at the same time), so they are not lost. So does a commit, even one queued with the last
    sync on the same worker (`Worker` counts outstanding commits apart from syncs); only the last
    sync is held to the 5 s limit, so it may still run when `on_exit` returns: the exit tests check
    the files and the local commits right after it, then `wait` for the last sync before checking
    the remote.
    On macOS, `scripts/check-macos-quit.sh` checks that quitting through `terminate:` (Cmd+Q, the
    quit Apple event) reaches `on_exit` and pushes (RTM-140; see "macOS" in
    [`doc/release-process.md`](../doc/release-process.md)).
- **Archiving** moves done items to the file's archive
  (`TodoLibrary::archive_path`: `done.txt` next to `todo.txt`, `<stem>.done.<ext>` otherwise; see
  `todotxt/AGENTS.md`), the items completed before today minus the file's age
  (`App::archive`; a done item without a completion date always moves), from the menu's Archive
  Done Items for the shown file, and, when the file's rule says so, for every loaded file once its
  check on open is done and then every 24 h (`archive_due`, in `logic`; `archived_at` per file,
  set by either). The repaint for the next one counts only the files that could archive then
  (loaded, no question open, not waiting), so a file that cannot archive never keeps the app
  repainting. The rule is `AppConfig::archive_rule`: each of the file's `[[files]]` keys
  `auto_archive` and `archive_older_than_days` where set, else the app-wide one. Saving Settings
  or a file's archive settings clears `archived_at` of each file whose rule changed
  (`rearchive`), so the new rule runs at once. Nothing happens when no item would move
  (`archivable`, tested against the library).
  - **A file's archive settings** (`archive.rs`, from the tab's context menu): "Use the app-wide
    setting (on|off, N days)", or the file's own checkbox and age (the Settings dialog's fields,
    `settings::archive_fields`); Save stores both keys in the file's entry, or clears both
    (`AppConfig::set_archive`). It shows the archive's path, and, when the archive's last check
    found it ignored (`archive_ignored`), that the archived items stay on this computer. Opening
    it on a synced file queues an `ArchiveState` job, so that note is current; a missing archive
    gives no note. Escape and the backdrop cancel.
  - **`Change::Archive`** changes nothing in the list when applied: `OpenFile::flush` archives
    (`TodoLibrary::archive`, which appends to the archive at once) under the write lock with the
    worker idle, right before the save, so a pull never meets half an archive. An archive asked
    for while the repository has a job outstanding therefore shows once the job ends. The commit
    lists the todo file and the archive (`rtm: archive <description>` or `rtm: archive <n> items`,
    a line of `rtm: N changes` with others); an ignored archive is written and left out by
    `commit_files`. An archive that moved nothing adds nothing to the commit, and a write error
    goes to the file line while the other changes are saved. When the todo file's save after it
    fails, the archive stays pending with its items (`Change::due_archive` is then none): the
    next flush does not archive again and commits the archive file with the save, and a reload
    meanwhile keeps those items out of the list. While the todo file's
    outside-changes question is open, nothing is committed, so the archive stays pending until
    the answer. It also stays pending while the edit dialog is open on an item of the file, since
    the dialog keeps its item by position (`form.index`); it is written with the dialog's Save,
    Delete or Move, or when Cancel closes it (`cancel_edit`).
  - **A synced file's archive is checked first**: an `ArchiveState` job reads its `Vcs::state`
    (none for a missing archive, as in rtmcli) and `archive_wait` holds the cutoff until it
    returns. Changes rtm did not commit set `archive_asking`, and `archive_question` asks ("Commit
    them" commits them as `rtm: commit outside changes`, then archives; "Not now" leaves both files
    until the next archive). It is kept apart from `asking`: it holds back no commits of the todo
    file and is shown only on its own tab, so the daily run never switches tabs.
  - A `done.txt` open in another tab is read again by the outside-change check like any file
    another program wrote.
- Tests are unit tests in `src/tests/`, one file per source file and topic (see Tests in the root
  `AGENTS.md`); rtmapp is a binary crate, so it has no integration tests, and its UI tests are
  unit tests too (see UI tests below). They use temp files and never open a window. `App` tests
  build `App { .. }` (with one `OpenFile`, or several for the sync and tab tests) directly with a temp `config_path` (see `app_with` and `bare_app` in
  `app_support_tests.rs`), never `config::config_path()`: a load or filter save would overwrite the
  user's real `rtm/config.toml`. They do not start sync; the sync tests call `connect` on scratch
  git remotes and clones (local paths, local config keeping the user's identity, signing, hooks and
  rerere out) and `wait` for the worker, which a headless `egui::Context` serves.
- **UI tests (RTM-86)** in `app_ui_tests.rs` drive the real app with `egui_kittest` (dev-dependency,
  `eframe` feature only): `build_eframe` runs `App::logic` and `App::ui` each frame, headless and
  in-process, with no display or GPU, so they run in `rust.yml` on all three OSes and in the Nix
  check phase like any other test. They click and type through the AccessKit tree, then check the
  todo.txt and config on disk.
  - The `harness` helper writes a temp todo.txt and `config.toml` (sync and the update check off)
    and starts the app with `App::with_config(cc, path, url)`, the constructor `App::new` calls
    with the real path and the real release list; `url` is a closed port (`harness_at` takes a
    local server's). Never `App::new` in a test. Temp dirs use a `ui-` prefix: all unit tests share one process, and
    two tests that pass `temp_dir` the same name share, and wipe, one directory.
  - Widgets are found by role and accessible name. A row checkbox is named after its item's
    description (and is toggled when done), like the row's text label, so queries name the role
    (`get_by_role_and_label(Role::CheckBox, …)`). The edit dialog's fields and the priority
    dropdown are `labelled_by` their labels; kittest then returns the field, not the label, for
    `get_by_label("Line")`. The quick-add input is the only `Role::TextInput` outside the
    dialog, except a tab's name field while it is renamed (the rename tests find it by its value).
  - kittest's accessibility check is on: after each `run()`, any visible input without an
    accessible name fails the test. A new input needs a name (a linked label, `accessible_name`, or
    a hint text).
  - The harness allows 60 steps per `run()` (the default 4 is too few for the modal fade and a
    focused text cursor).
  - File dialogs are not clicked (they would open a real dialog): a test hands the app the
    dialog's result with `dialog_returned`, as the file tests do.
  - A row's text label is clicked with `click_row` (`Side::Start` for the description, `Side::End`
    for the last section), not `.click()`: kittest clicks a node at its centre, which may fall on
    a tag and filter instead of opening the edit dialog (RTM-150).
  - With the calendar open (a date field has focus), a click elsewhere in the dialog only closes it,
    so the edit test presses Escape before Save.
  - Not covered: screenshot snapshots (kittest's `snapshot`/`wgpu` features would need a GPU or
    software renderer and stored images), and the sync dialogs.

---

## Look

`theme.rs` and the widgets reproduce the palettes, spacing, radii, borders and shadows of
`rtmapp/src/styles.css` at `5076649`, in both themes. The theme follows the system preference;
`RTMAPP_THEME=light` or `dark` forces one.

- **Reference sizes,** read from the DOM of the app at `5076649`: header 50 px, sidebar 220 px,
  text input 37 px, list rows 46 px, dialog 500 px wide. The sidebar and dialog widths are set directly; the others
  follow from the CSS paddings and font sizes the code reproduces.
- **How it was compared (RTM-33):** the unmodified frontend at `5076649` in Chromium with its
  backend mocked, against screenshots of an egui prototype with the same sample items. Chromium is
  not the webview that frontend ran in, so small text-rendering differences were expected.
- **Focus ring:** a 3 px translucent stroke painted outside the input's border.
- **Dialogs** share `theme::dialog_frame` (the edit dialog's CSS frame). The questions (Git or
  Pijul, outside changes, untracked, closing a tab) go through `theme::question`: a bold title, a
  muted explanation, and the buttons on the right with the main answer rightmost.
- **Item text:** one `LayoutJob` per row (`list::row_job`), with per-span font, colour and
  strikethrough.
- **Known differences from `styles.css`:**
  - egui has no font weights: Inter Regular is the text face and SemiBold is the `bold` family (title,
    headings, priorities). The CSS weight 500 of the labels rendered regular under
    `font-synthesis: none`, so labels are regular.
  - The ☐ and ☑ glyphs are missing from most fonts, so the list's checkboxes are painted, and so is
    the edit dialog's trash button (`theme::trash_button`, with an accessible name). The sidebar
    filters use egui's checkbox with a grey outline, and the dialog's priority a `ComboBox` styled like
    the text inputs, in place of the native checkbox and `<select>`.
  - The CSS 0.2 s hover transition and egui's modal fade are not matched.
- **History:** the egui prototype, its full findings (`FINDINGS.md`) and its screenshot script
  (`shots.sh`) were in `spikes/egui-theme/`, last changed in `5076649`, until RTM-47 removed them.

---

## Fonts and licence

Inter 4.0 (`Inter-Regular.otf`, `Inter-SemiBold.otf`) is embedded with `include_bytes!`, from the
official `Inter-4.0.zip` release of github.com/rsms/inter, with `assets/fonts/Inter-LICENSE.txt` (SIL
Open Font License 1.1) next to it. The licence requires its text and the copyright notice to accompany
every redistributed copy, so **installers and packages must ship `Inter-LICENSE.txt`**. The Nix package
installs it under `share/licenses/rtmapp`, the deb and the AppImage under `usr/share/doc/rtmapp/`, the
MSI next to `rtmapp.exe`, and the macOS bundle in `Contents/Resources/`.

---

## App icon

A page whose first line is ticked, on a Rust-orange rounded square (`#ce422b`; the tick box is the
done green `#28a745`). `assets/icons/rtmapp.svg` is the master; `rtmapp-small.svg` is a simplified
variant (no text lines, a larger tick) for 16 and 24 px, where the master's lines blur. Edit the SVGs
by hand and keep them plain (no Inkscape metadata); every other file in `assets/icons/` is generated
from them and keeps its name, because the Nix packages and the installers refer to those names.

Regenerate after changing an SVG (from `rtmapp/assets/icons/`; `inkscape` is not in the dev shell):

```sh
t=$(mktemp -d)
for s in 16 24; do inkscape rtmapp-small.svg --export-type=png --export-width=$s --export-filename=$t/$s.png; done
for s in 32 48 64 128 256 512 1024; do inkscape rtmapp.svg --export-type=png --export-width=$s --export-filename=$t/$s.png; done
cp $t/16.png 16x16.png; cp $t/24.png 24x24.png; cp $t/32.png 32x32.png
cp $t/128.png 128x128.png; cp $t/256.png 128x128@2x.png; cp $t/512.png icon.png
nix-shell -p icoutils --run "icotool -c -o icon.ico $t/16.png $t/24.png $t/32.png $t/48.png $t/64.png $t/128.png -r $t/256.png"
nix-shell -p libicns --run "png2icns icon.icns $t/16.png $t/32.png $t/128.png $t/256.png $t/512.png $t/1024.png"
```

`icotool -r` stores the 256 px entry as PNG (ImageMagick writes it as an uncompressed bitmap, over three
times the size). The Nix packages install the PNGs as hicolor `rtmapp.png` from 16 to 512 px and the
master as `scalable/apps/rtmapp.svg`; the 16 and 24 px PNGs keep panels from scaling the master down.

The window icon (title bar and taskbar on Windows and X11) is `128x128@2x.png`, embedded in `main.rs`;
a test checks that it decodes. Wayland compositors take the icon from the desktop entry instead, and
macOS (Finder, Dock) from the bundle, which carries `icon.icns` as `Contents/Resources/rtmapp.icns`. Explorer and the taskbar take `rtmapp.exe`'s icon from its
resources: `build.rs` embeds `icon.ico` there (an installer can only set its shortcuts' icon). The deb
and the AppImage install the same icons and desktop entry as the Nix package; the MSI uses `icon.ico`
for its shortcuts and the Add/Remove Programs entry.

---

## File dialog

`rfd` uses the `xdg-portal` backend on Linux, so a running `xdg-desktop-portal` with a FileChooser
backend (for example `-gtk` or `-kde`) is needed at runtime. rfd reaches the portal through
`libdbus-1.so.3`, which it loads with `dlopen`. If libdbus or the portal fails, `rfd` tries `zenity`
and then returns `None`, which is also what a cancelled dialog returns, so the UI cannot tell the two
apart. The fallback is the `gtk3` feature (`rfd = { version = "0.18", default-features = false, features =
["gtk3"] }`), which needs GTK 3 at runtime.

`rfd` logs both failures at `error` level, and `env_logger` prints them to stderr: run the app from a
terminal to see why "Load File" did nothing. A cancel logs nothing. `RUST_LOG=warn` (or `debug`) shows
more. Windows release builds have no console (see Conventions), so there the log is not visible; use a
debug build.

A load error (unreadable file, missing path) is shown above the list.

**The dialogs do not block the UI (RTM-65).** A synchronous `rfd::FileDialog` inside `ui` stopped the
window from repainting until it closed, so it looked hung. Now `pick_file` and `new_file` create an
`rfd::AsyncFileDialog` future on the UI thread, parented to the window (`set_parent` with
`eframe::Frame`), and `show_dialog` awaits it with `pollster::block_on` on a new thread, which sends
the path (or `None`) over a channel and calls `request_repaint`. The future must be created on the UI
thread: on macOS rfd runs the AppKit panel there, which the sync dialog on a worker thread cannot do.
`dialog_result`, called from `logic`, applies the result with `open_file` or `create_file`, but only
while no item is being edited: on Linux the window still takes input behind the portal dialog, so
the edit dialog may open meanwhile, and opening a file shows its tab. Until then the result waits in
the channel. A
cancel, a failure (logged by rfd, as before) or a dialog thread that died clears the dialog and
changes nothing. The menu's New File and Load File are disabled while a dialog is open. Closing the app with a
dialog open leaves the thread to end with the process; it writes nothing.

"New File" (RTM-55) shows a save dialog (`.txt` filter, default name `todo.txt`), creates the file
empty (`File::create`) and opens it through the same path as "Load File" (`open_file`: config, check
on open). An existing file chosen there is **replaced** with an empty one: every backend `rfd` uses
asks before returning it (the portal's backends, gtk3, `zenity --confirm-overwrite`, the Windows and
macOS save panels). A file open in a tab is not replaced: its tab would keep the old items and
write them back, so the app line asks to close its tab first. A new file inside a repository is
untracked, so the check on open asks "Add it"; replacing a tracked file leaves it modified, so it
asks "Commit them" (which commits and syncs the empty file) or "Don't open" (the old items stay
only in the file's history).

---

## Build & Run

```sh
# Linux: enter the dev shell first (from the repo root)
nix-shell

cargo run -p rtmapp
cargo test -p rtmapp

# Or as a Nix package (Linux; tests run during the build)
nix build .#rtmapp      # or: nix-build -A rtmapp
```

The binary links no native libraries beyond glibc; it loads Wayland, xkbcommon, X11, GL, Vulkan,
fontconfig and libdbus with `dlopen`. The dev shell puts them on `LD_LIBRARY_PATH`, and the Nix
package on the binary's rpath (`eguiDeps` in `default.nix`, see [`doc/nix-packaging.md`](../doc/nix-packaging.md)).

What it needs at run time (RTM-38); the deb's `depends` and `suggests` and the RPM's `requires` and
`suggests` (by soname, RTM-9) in `Cargo.toml` follow this. The Wayland entries were found by starting
it on Wayland with reduced `LD_LIBRARY_PATH` sets and checking that it draws; the X11 list is what a
full run under XWayland loaded, not reduced further:

- **Wayland (required):** `libwayland-client.so.0` (without it winit fails with `NoWaylandLib`) and
  `libxkbcommon.so.0` (winit panics with `XKBNotFound`).
- **GPU (one of):** `libvulkan.so.1`, or `libEGL.so.1` plus `libwayland-egl.so.1` (without the latter
  the GL path panics). With neither, wgpu fails to create a surface. The driver itself comes with the
  system (Mesa).
- **Fonts (required by the deb):** `libfontconfig.so.1`. The UI starts and draws with the bundled Inter
  without it, but has no fallback for characters Inter lacks (CJK, emoji, many symbols).
- **Optional (Suggests):** the X11 set, used only without `WAYLAND_DISPLAY`: `libX11.so.6`,
  `libX11-xcb.so.1`, `libXcursor.so.1`, `libXi.so.6`, `libxkbcommon-x11.so.0`. GNOME is Wayland-only
  from Ubuntu 25.10 and Debian forky; X11 matters mainly for older or non-GNOME X sessions.
- **File dialog:** `rfd` talks to the XDG desktop portal over D-Bus through `libdbus-1.so.3` (required
  by the deb and the RPM; without it rfd falls back to `zenity`), so the deb also depends on
  `xdg-desktop-portal` and a backend that implements `org.freedesktop.impl.portal.FileChooser`: gtk,
  gnome or kde on jammy. `xdg-desktop-portal-wlr` (and Hyprland's portal) has none, so wlroots desktops
  need gtk beside it. The dialog was not opened in those reduced runs.

To try it without touching your own config, point `XDG_CONFIG_HOME` at a scratch directory that has an
`rtm/config.toml` with a `file_name` line.

`RTMAPP_THEME=light` or `RTMAPP_THEME=dark` forces a theme instead of following the system, for
screenshots of both themes; any other value is ignored.

---

## Packaging

Built by the Release workflow ([`doc/release-process.md`](../doc/release-process.md)). The deb and the AppImage install
the binary, the desktop entry, the hicolor icons and both licences; the MSI installs `rtmapp.exe`
(icon embedded), both licences and the Start Menu and desktop shortcuts; the dmg holds the bundle with
the binary, `Info.plist`, the icon and both licences.

- **deb:** `[package.metadata.deb]` in `Cargo.toml` (cargo-deb). `depends` and `suggests` follow the
  run-time list under Build & Run.
- **RPM:** `[package.metadata.generate-rpm]` in `Cargo.toml` (cargo-generate-rpm); `requires` and
  `suggests` follow the same list, by soname (see "Linux (RTM-8)" in [`doc/release-process.md`](../doc/release-process.md)).
- **AppImage:** `scripts/build-appimage.sh <binary> <version> <output>` (also runs locally; set
  `APPIMAGE_TOOLS_DIR` to keep its downloads).
- **dmg:** `scripts/build-macos.sh <binary> <version> <output.dmg>`, on a Mac only. Bundle
  `Rusty Todo.txt Manager.app`, executable `rtmapp`, metadata from `assets/Info.plist` (identifier
  `com.brcha.rtm`, minimum macOS 11.0, `@VERSION@` replaced by the version and `@BUNDLE_VERSION@`
  by the bundle version, which differ for a beta: see "Versioning" in `doc/release-process.md`),
  ad-hoc signature. The
  Release workflow passes a universal binary; a local `target/release/rtmapp` works too, for the host's
  architecture only. Gatekeeper blocks the first launch of a downloaded copy (see the README).
- **MSI:** `wix/main.wxs`, built with `cargo wix -p rtmapp --no-build` on Windows. It replaces the MSI
  of versions up to 0.1.3, so it keeps what that MSI had where it matters. That MSI, decompiled with
  WiX's `dark.exe` during RTM-38, had:
  - UpgradeCode `E0E423D1-1101-50D4-BAEE-4A27FA127509`, per-machine, `MajorUpgrade` allowing
    downgrades — **kept** (the UpgradeCode must never change);
  - Manufacturer `brcha` and the HKCU key `Software\brcha\Rusty Todo.txt Manager`, whose `InstallDir`
    value is read back by a `RegistrySearch`, so an upgrade keeps a custom install folder — **kept**
    (the Release workflow tests it);
  - install folder `Program Files\Rusty Todo.txt Manager` with the exe at its root, desktop shortcut,
    "Launch" checkbox on the finish screen — **kept**; the shortcuts are optional features here.
    Since RTM-216 the checkbox starts the app through `explorer.exe`, not as msiexec's child: the
    client msiexec runs with the RedirectionTrust mitigation, which its children inherit, and under
    it Scoop's shims cannot follow their `apps\<app>\current` junction, so git and pijul failed;
  - Start Menu shortcut inside a `Rusty Todo.txt Manager` folder — **now directly in Programs**;
  - AppUserModelID `com.brcha.rtm` on that shortcut — **kept**, on both shortcuts; the app sets the same
    ID at startup (RTM-48), and the Release workflow reads it back from the installed shortcuts;
  - an Uninstall shortcut in the install folder — **dropped** (Settings > Apps uninstalls);
  - a "PATH Environment Variable" feature that only referenced the exe and never set PATH, and the
    WebView2 bootstrapper — **dropped**.

---

## Known Issues

- Dialog failures look like a cancel in the UI; the cause is on stderr (see File dialog above).
- The edit dialog does not scroll: a `ScrollArea` inside egui's `Modal` stays too short. The form fits
  the default window; revisit if it grows (see the `shortcut:` comment in `edit::show`).
