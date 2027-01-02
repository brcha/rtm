use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};

use super::*;

/// A fresh directory whose name contains spaces, under the system temp dir.
pub(super) fn temp_dir(name: &str) -> PathBuf {
    // Its own directory per call: the cases of one test run side by side.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("rtmapp test {pid} {call} {name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    dir
}

/// An app on a temp todo.txt with `contents`. The config path is in the temp dir too, so a
/// test can never write the user's real config.
pub(super) fn app_with(dir: &Path, contents: &str) -> App {
    let file = dir.join("todo.txt");
    std::fs::write(&file, contents).unwrap();
    bare_app(dir, Some(load_library(&file).unwrap()))
}

/// An app on `library` with its config in `dir`, built directly: no window, no sync started.
pub(super) fn bare_app(dir: &Path, library: Option<TodoLibrary>) -> App {
    App {
        config: AppConfig::default(),
        config_path: dir.join("config.toml"),
        active: library
            .as_ref()
            .map(|library| PathBuf::from(&library.file_name)),
        files: library
            .into_iter()
            .map(|library| OpenFile::loaded(library, None))
            .collect(),
        error: None,
        config_error: None,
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
        updates: UpdateCheck::new(String::new(), false, Instant::now()),
        next_disk_check: Instant::now(),
        focused: false,
        write_unlocked: false,
        exit: None,
        sidebar_open: false,
        handles: Handles {
            ctx: egui::Context::default(),
            locks: LockDir::Shared,
            leave: Arc::default(),
        },
        mobile: false,
        insets: Arc::default(),
        pasted: Arc::default(),
        leaving: None,
        access: None,
        host_keys: HashMap::new(),
        locked_tasks: Vec::new(),
        locked_token: None,
    }
}

/// The error lines shown, the app's first.
pub(super) fn errors(app: &App) -> Vec<&str> {
    [&app.error, &app.file().unwrap().error]
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect()
}

pub(super) fn file_lines(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("todo.txt"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// Gives the app a file dialog that has already returned `path`.
pub(super) fn dialog_returned(app: &mut App, path: Option<PathBuf>, then: OnPath) {
    let (send, receive) = mpsc::channel();
    send.send(path).unwrap();
    app.dialog = Some((receive, then));
}

pub(super) fn open_editor(app: &mut App, index: usize) -> &mut EditForm {
    app.open_editor(index);
    app.editing.as_mut().unwrap()
}

/// Closes the shown file as a conflict in a repository of its directory would.
pub(super) fn close_by_conflict(app: &mut App, vcs: rtmsync::Vcs) {
    let mobile = app.mobile;
    let file = app.file_mut().unwrap();
    let root = file.path.parent().unwrap().to_owned();
    file.repo = Some(RepoKey { root, vcs });
    file.close_conflicted(mobile);
}

/// Makes `link` a symbolic link to `target` and returns the message refusing it.
#[cfg(unix)]
pub(super) fn symlink(target: &Path, link: &Path) -> String {
    std::os::unix::fs::symlink(target, link).unwrap();
    // canonicalize: the temp directory is reached through a symlink on macOS.
    let target = target
        .canonicalize()
        .unwrap_or_else(|_| link.parent().unwrap().join(target));
    format!(
        "'{}' is a symbolic link to '{}'; open '{}' instead",
        link.display(),
        target.display(),
        target.display()
    )
}

/// Makes `path` read-only, so saving it fails, and returns the permissions to restore.
pub(super) fn read_only(path: &Path) -> std::fs::Permissions {
    let original = std::fs::metadata(path).unwrap().permissions();
    let mut permissions = original.clone();
    permissions.set_readonly(true);
    std::fs::set_permissions(path, permissions).unwrap();
    original
}

// Scratch git remotes and clones on local paths, no network.

pub(super) fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Local config that keeps the user's global identity, signing, hooks and rerere out.
pub(super) fn isolate(repo: &Path, scratch: &Path) {
    let hooks = scratch.join("no hooks");
    git(repo, &["config", "user.name", "rtm test"]);
    git(repo, &["config", "user.email", "rtm@example.com"]);
    git(repo, &["config", "commit.gpgsign", "false"]);
    git(repo, &["config", "core.hooksPath", hooks.to_str().unwrap()]);
    git(repo, &["config", "rerere.enabled", "false"]);
}

/// A bare `remote` and clones `a` and `b` sharing a tracked `todo.txt` holding `lines`.
pub(super) fn remote_and_clones(name: &str, lines: &str) -> PathBuf {
    let dir = temp_dir(name);
    std::fs::create_dir_all(dir.join("no hooks")).unwrap();
    git(&dir, &["init", "--quiet", "--bare", "remote"]);
    isolate(&dir.join("remote"), &dir);
    let hooks = format!("core.hooksPath={}", dir.join("no hooks").to_str().unwrap());
    for clone in ["a", "b"] {
        git(&dir, &["clone", "--quiet", "-c", &hooks, "remote", clone]);
        isolate(&dir.join(clone), &dir);
        if clone == "a" {
            std::fs::write(dir.join("a/todo.txt"), lines).unwrap();
            git(&dir.join("a"), &["add", "todo.txt"]);
            git(&dir.join("a"), &["commit", "--quiet", "-m", "start"]);
            git(&dir.join("a"), &["push", "--quiet", "-u", "origin", "HEAD"]);
        }
    }
    git(&dir.join("b"), &["pull", "--quiet"]);
    dir
}

/// The subjects of the last `count` commits of `repo`, the latest first.
pub(super) fn subjects(repo: &Path, count: usize) -> String {
    git(repo, &["log", &format!("-{count}"), "--format=%s"])
}

/// Commits `lines` as `todo.txt` in the clone `b` of `remote_and_clones` and pushes them.
pub(super) fn push_from_b(dir: &Path, lines: &str) {
    std::fs::write(dir.join("b/todo.txt"), lines).unwrap();
    git(&dir.join("b"), &["commit", "--quiet", "-am", "from b"]);
    git(&dir.join("b"), &["push", "--quiet"]);
}

/// The narrowest window the app supports.
pub(super) const NARROW: egui::Vec2 = crate::fixtures::PORTRAIT;

/// `main`'s window size, 900 x 650.
pub(super) const WIDE: egui::Vec2 = egui::vec2(900.0, 650.0);

pub(super) const FILTERS: [&str; 4] = [
    "Show completed items",
    "Show future items",
    "Hide items without due date",
    "Reverse sort order",
];

/// The app as `main` starts it, on a temp config naming a temp todo.txt with `contents`. `config`
/// adjusts the config first; sync and the update check are off, and the release list is on a
/// closed port. The window has `main`'s size, so the edit dialog fits.
pub(super) fn harness(
    dir: &Path,
    contents: &str,
    config: impl FnOnce(&mut AppConfig),
) -> Harness<'static, App> {
    harness_at(dir, contents, closed_url(), config)
}

/// `harness` with the release list at `update_url`.
pub(super) fn harness_at(
    dir: &Path,
    contents: &str,
    update_url: String,
    config: impl FnOnce(&mut AppConfig),
) -> Harness<'static, App> {
    harness_in(dir, contents, update_url, WIDE, config)
}

/// `harness_at` in a window of `size`.
pub(super) fn harness_in(
    dir: &Path,
    contents: &str,
    update_url: String,
    size: egui::Vec2,
    config: impl FnOnce(&mut AppConfig),
) -> Harness<'static, App> {
    harness_stepping(dir, contents, update_url, size, 0.25, config)
}

/// `harness_in` with `step_dt` seconds between frames: two clicks a few frames apart are a
/// double-click when it is small.
pub(super) fn harness_stepping(
    dir: &Path,
    contents: &str,
    update_url: String,
    size: egui::Vec2,
    step_dt: f32,
    config: impl FnOnce(&mut AppConfig),
) -> Harness<'static, App> {
    let file = dir.join("todo.txt");
    std::fs::write(&file, contents).unwrap();
    let mut settings = AppConfig {
        file_name: Some(file.to_string_lossy().into_owned()),
        sync: false,
        check_for_updates: false,
        ..AppConfig::default()
    };
    config(&mut settings);
    let config_path = dir.join("config.toml");
    settings.save(&config_path).unwrap();
    let mut harness = Harness::builder()
        .with_size(size)
        .with_step_dt(step_dt)
        // The modal's fade and a focused text cursor take more frames than the default 4.
        .with_max_steps(60)
        .build_eframe(|cc| App::with_config(cc, config_path, update_url, LockDir::Shared, None));
    harness.run();
    harness
}

/// A release-list URL nothing listens on, so a check through it fails.
pub(super) fn closed_url() -> String {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    format!("http://127.0.0.1:{port}/releases.json")
}

/// The items shown, in list order: the names of the row checkboxes.
pub(super) fn rows(harness: &Harness<'_, App>) -> Vec<String> {
    harness
        .get_all_by_role(Role::CheckBox)
        .filter_map(|node| node.accesskit_node().label())
        .filter(|label| !FILTERS.contains(&label.as_str()))
        .collect()
}

// Sync activity: scratch git remotes and clones on local paths, no network. A spinner repaints
// every frame, so these tests step instead of `run`, which waits for a frame without a repaint.

/// The app on `a/todo.txt` of `remote_and_clones` with sync on, not yet stepped.
pub(super) fn synced_harness(dir: &Path) -> Harness<'static, App> {
    synced_harness_in(dir, WIDE)
}

/// `synced_harness` in a window of `size`.
pub(super) fn synced_harness_in(dir: &Path, size: egui::Vec2) -> Harness<'static, App> {
    let config_path = dir.join("config.toml");
    AppConfig {
        file_name: Some(dir.join("a/todo.txt").to_string_lossy().into_owned()),
        sync: true,
        check_for_updates: false,
        ..AppConfig::default()
    }
    .save(&config_path)
    .unwrap();
    Harness::builder()
        .with_size(size)
        .with_max_steps(60)
        .build_eframe(|cc| App::with_config(cc, config_path, closed_url(), LockDir::Shared, None))
}

/// Steps until no worker is busy, no file is being checked or waits for the write lock and no
/// closed repository is left.
pub(super) fn wait_idle(harness: &mut Harness<'_, App>) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        harness.step();
        let app = harness.state();
        if !app.busy()
            && app.closing.is_empty()
            && !app
                .files
                .iter()
                .any(|file| file.checking || file.locked_out.is_some())
        {
            break;
        }
        assert!(Instant::now() < deadline, "the worker never finished");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// `wait_idle`, then runs until the frames are quiet.
pub(super) fn settle(harness: &mut Harness<'_, App>) {
    wait_idle(harness);
    harness.run();
}

/// Steps until `done` holds, for what the thread of `repos` answers.
pub(super) fn wait_until(harness: &mut Harness<'_, App>, done: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        harness.step();
        if done(harness.state()) {
            break;
        }
        assert!(Instant::now() < deadline, "the thread never answered");
        std::thread::sleep(Duration::from_millis(20));
    }
    harness.run_steps(2);
}

/// Types `text` into the field named `field`.
pub(super) fn type_into(harness: &mut Harness<'_, App>, field: &str, text: &str) {
    let input = harness.get_by_role_and_label(Role::TextInput, field);
    input.focus();
    input.type_text(text);
    harness.run_steps(2);
}

/// The one Git configuration the linked backend reads outside a clone in this test process, empty
/// at the start and held for as long as the test reads or writes the default identity.
#[cfg(feature = "linked")]
pub(super) fn config_home() -> std::sync::MutexGuard<'static, PathBuf> {
    static HOME: std::sync::LazyLock<std::sync::Mutex<PathBuf>> = std::sync::LazyLock::new(|| {
        let dir = temp_dir("config-home");
        rtmsync::set_config_home(&dir).unwrap();
        std::sync::Mutex::new(dir)
    });
    let home = HOME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _ = std::fs::remove_file(home.join(".gitconfig"));
    home
}

// The update notice and its settings.

/// Answers one request with a release list holding the stable release `version`.
#[cfg(feature = "update-check")]
pub(super) fn serve_release(version: &str) -> (String, std::thread::JoinHandle<()>) {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/releases.json", listener.local_addr().unwrap());
    let body = format!(
        r#"{{"schema": 1, "releases": [{{"version": "{version}", "channel": "stable", "date": "2026-11-06", "url": "https://rtm.example/news/{version}/"}}]}}"#
    );
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                break;
            }
        }
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).unwrap();
    });
    (url, server)
}

#[cfg(feature = "update-check")]
pub(super) const NOTICE: &str = "Rusty Todo.txt Manager 999.0.0 is available";

/// Steps frames until the notice shows, for 5 s at most: the check runs on its own thread.
#[cfg(feature = "update-check")]
pub(super) fn wait_for_notice(harness: &mut Harness<'_, App>) {
    let start = Instant::now();
    while harness.query_by_label(NOTICE).is_none() {
        assert!(start.elapsed() < Duration::from_secs(5), "no notice");
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
}

// The menu, the tabs and the dialogs.

pub(super) fn open_menu(harness: &mut Harness<'_, App>) {
    harness.get_by_label("Menu").click();
    harness.run();
}

/// The menu entry named `name`. Its accessible name ends in the shortcut, which differs between
/// macOS and the others, so only the start is matched.
pub(super) fn entry<'h>(
    harness: &'h Harness<'_, App>,
    name: &'static str,
) -> egui_kittest::Node<'h> {
    harness.get_by(move |node| {
        node.role() == Role::Button && node.label().is_some_and(|label| label.starts_with(name))
    })
}

/// Opens the Settings dialog from the menu.
pub(super) fn open_settings(harness: &mut Harness<'_, App>) {
    open_menu(harness);
    entry(harness, "Settings…").click();
    harness.run();
}

pub(super) fn tab<'h>(harness: &'h Harness<'_, App>, name: &'h str) -> egui_kittest::Node<'h> {
    harness.get_by_role_and_label(Role::Tab, name)
}

/// Right-clicks the tab `name` and picks Archive Settings… from its context menu.
pub(super) fn open_archive_settings(harness: &mut Harness<'_, App>, name: &str) {
    tab(harness, name).click_secondary();
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "Archive Settings…")
        .click();
    harness.run();
}

/// Opens the chooser of a narrow window from the title bar.
pub(super) fn open_chooser(harness: &mut Harness<'_, App>) {
    harness.get_by_label_contains("Open files:").click();
    harness.run();
}

/// Presses the cross of the row `name` in the chooser.
pub(super) fn close_row(harness: &mut Harness<'_, App>, name: &str) {
    harness
        .get_by_role_and_label(Role::Button, &format!("Close {name}"))
        .click();
    harness.run();
}

/// Picks `entry` from the menu of the row `name` in the chooser.
pub(super) fn pick_from_row_menu(harness: &mut Harness<'_, App>, name: &str, entry: &str) {
    harness
        .get_by_role_and_label(Role::Button, &format!("Tab menu of {name}"))
        .click();
    harness.run();
    harness.get_by_role_and_label(Role::Button, entry).click();
    harness.run();
}

pub(super) fn edit_row(harness: &mut Harness<'_, App>, item: &str) {
    harness.get_by_role_and_label(Role::Label, item).click();
    harness.run();
}

/// The harness on `todo.txt` and `work.txt` ("Report"), both in the session, `work.txt` shown
/// when `work_active`, labelled "Work".
pub(super) fn two_tabs(dir: &Path, work_active: bool) -> Harness<'static, App> {
    two_tabs_in(dir, WIDE, work_active)
}

/// `two_tabs` in a window of `size`.
pub(super) fn two_tabs_in(
    dir: &Path,
    size: egui::Vec2,
    work_active: bool,
) -> Harness<'static, App> {
    let work = dir.join("work.txt");
    std::fs::write(&work, "Report\n").unwrap();
    harness_in(dir, "Alpha\n", closed_url(), size, |config| {
        let todo = config.file_name.clone().unwrap();
        let work = work.to_string_lossy().into_owned();
        config.add_file(&todo);
        config.add_file(&work);
        config.files.last_mut().unwrap().name = Some("Work".into());
        if work_active {
            config.set_active(&work);
        }
    })
}

/// Every control on screen lies across the window, none cut at either side.
pub(super) fn controls_across(harness: &Harness<'_, App>) {
    let window = harness.ctx.content_rect();
    let controls = by().predicate(|node| {
        matches!(
            node.role(),
            Role::Button
                | Role::CheckBox
                | Role::RadioButton
                | Role::TextInput
                | Role::ComboBox
                | Role::SpinButton
        )
    });
    for node in harness.query_all(controls) {
        let rect = node.rect();
        let label = node.accesskit_node().label();
        assert!(
            rect.min.x >= window.min.x - 0.5 && rect.max.x <= window.max.x + 0.5,
            "{label:?} {rect:?}"
        );
    }
}

/// Every dialog and popup shown lies within the window.
pub(super) fn floating_inside(harness: &Harness<'_, App>) -> usize {
    let window = harness.ctx.content_rect();
    let layers = harness.ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|layer| layer.order == egui::Order::Foreground)
            .filter_map(|layer| Some((layer, m.area_rect(layer.id)?)))
            .collect::<Vec<_>>()
    });
    assert!(!layers.is_empty());
    for (layer, rect) in &layers {
        assert!(
            window.expand(0.5).contains_rect(*rect),
            "{layer:?} {rect:?}"
        );
    }
    layers.len()
}
