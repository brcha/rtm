# AGENTS.md — rtmapp

The egui/eframe desktop app; its look, icons, run-time libraries and file dialog are in [doc/rtmapp.md](../doc/rtmapp.md).

- `rtmapp` is the binary, the Wayland app id and X11 `WM_CLASS`, the desktop entry's file name, `StartupWMClass`, `Exec`, `Icon` and `CFBundleExecutable`; keep them all equal.
- rtmapp is a library with one public entry per platform (`run` on the desktop) and a binary that only calls it; its modules stay private, so the dead-code lint covers every item, and no `allow(dead_code)` is added.
- `#[cfg(target_os = "android")]` goes only on items that name a crate or a system service the other platform lacks, and on items only those use (the Android clippy run names them as dead code); every UI difference goes through `App::mobile`, which tests switch on (`app_mobile_tests.rs`).
- The AppUserModelID `com.brcha.rtm` is set at startup and on the MSI shortcuts; the MSI's UpgradeCode never changes.
- The config, `rtm/config.toml` under `dirs::config_dir()` (on Android `config.toml` in the app's directory), keeps the 0.1.x schema: never rename keys or change defaults; a new key gets its default in the manual `impl Default`.
- The config is written only after a user action or a successful load, never at startup, and never while it failed to load.
- Tests never touch the real config: build `App` with a temp `config_path` (`app_with`, `bare_app`) or through `App::with_config`, never `App::new` or `config::config_path()`.
- UI tests (`egui_kittest`, headless): every visible input needs an accessible name; temp directories need unique names (`ui-` prefix), as tests share a process.
- UI tests use `step` or `run_steps`, never `run()`, while a spinner shows or a dragged row is held at the list's edge: both repaint every frame.
- UI tests click row text with `click_row`, not `.click()` (the centre may hit a tag), and feed file dialogs with `dialog_returned`; rows are dragged with `drag_row`, never with `drop_at` (it removes the pointer before the drop is seen).
- egui 0.37: `eframe::App::ui` (not `update`) and `egui::Panel`; a `Popup` inside a `Modal` must be its sublayer; popup hit areas use `Sense::CLICK`.
- A popup closes itself only on a pointer click or Escape, so an entry picked in a popup calls `ui.close()`.
- Exit runs in the frames: `exit_frame` cancels a close request until `exit_step` is done, and `on_exit` only finishes, blocking, what is left when no close request came.
- `system_theme::watch` starts in `desktop::run` only, never in `App::with_config`, so tests never read the desktop's colour scheme.
- The UI thread never blocks (the one exception: at start, before the first frame, `system_theme::watch` waits at most 200 ms for the portal's first answer): git and pijul run on one worker per repository, file dialogs on their own thread (the future is created on the UI thread, for macOS), and the write lock is only tried briefly.
- `flush` takes the write lock, then checks for outside changes, then saves, never in another order.
- The flush of a synced file writes one pending change per pass (the file on disk plus that change), so each is its own commit, and an archive goes last.
- Outside its tests, rtmapp takes every write lock through `App`'s `LockDir`, a copy of which each worker owns, never through `WriteLock::acquire`, which is not compiled on Android; the tests still call it to play another rtm process.
- After a write made without the lock at exit, the worker commits without taking it, and `write_unlocked` stays on until the exit is done: a commit waiting for the lock would keep the next held change from being written.
- `Change::Toggle` carries the seed of the uuids its completion makes and the items it takes; a change that makes uuids is redone with the same ones, or later changes lose their items, and a completion that would take other items is dropped.
- `Change::AddSub` and `Change::SetParent` carry the parent as it was and the uuid the parent has or receives, made when the change is created; the add row's sub-item mode finds its parent by index and equal item (`sub_item_parent`) and takes the changed parent after its own add and after a Save of it.
- The pick mode finds its item by index and equal item (`moved_item`), and the rows that can be picked come from `TodoLibrary::possible_parents`, never from a rule of rtmapp's own; `pick_parent` checks the row again, and Escape leaves the mode only when no popup, modal, open sidebar or tab rename is using the key.
- A drag is the pick mode with `MoveMode::drag` set: only the row's own `Ui` senses drags (`Sense::CLICK | Sense::DRAG`, the bare flags, so rows stay out of the Tab order), never its widgets, and not on a done item, in the pick mode, in a file with broken links or once a touch screen was seen; it shows no line and ends when egui's drag ends (`dragged_id`), after the frame's row action.
- The item menu's Move to and Delete open the edit dialog at its question (`open_editor`, then `ask_move` or `ask_delete`) and never move or delete on their own.
- A move takes the `sub:` off the moved item only in the copy the target gets (`Change::MoveIn`), when the change is made; `Change::MoveOut` keeps it in `original`, `edited` and `removing`, so its redo still finds the item and a failed move puts it back under its parent.
- Rows report the item's index in the file, never its place in the filtered list.
- A file with repeated uuids, a link cycle or a missing parent takes no change but the fix of the problem `OpenFile::broken_links` names, in that order: `apply`, `refuse_stale`, `move_item`, `archive` and `queue_archive` enforce it through that method, and a new way for a change to enter a file must too.
- The window's width alone picks the layout (`NARROW_WIDTH`), never the platform; everything must work at 360 px, and a new dialog or row gets a check in `app_narrow_tests.rs`.
- Dialogs are built with `theme::dialog`, which fits them to the window and scrolls them; only the exit overlay and the open sidebar use `Modal` directly.
- Links open only `http`, `https` and `mailto` (never `file://`); the update notice opens only `https` release pages.
- `desktop::run` checks for `rtmapp mcp` before the logger and eframe: nothing else may write to stdout.
- Release builds use the Windows subsystem, so no console and no log; use a debug build to see `rfd`'s errors.
- Inter's licence (`assets/fonts/Inter-LICENSE.txt`) ships in every package.
- Edit only the SVG masters in `assets/icons/`; the other files there are generated and keep their names.
- To run it without your own config, point `XDG_CONFIG_HOME` at a scratch directory; a scratch config with `theme = "light"` or `"dark"` in `rtm/config.toml` forces a theme.
