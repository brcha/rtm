use super::support_tests::*;
use super::*;
use crate::fixtures::each_interface;
use rstest::rstest;
use rstest_reuse::apply;

#[test]
fn a_commit_message_names_the_line_of_the_item() {
    let item: TodoItem = "(A) 2026-10-30 Pay bill +Home @online due:2026-11-01 rec:w"
        .parse()
        .unwrap();
    let change = Change::Toggle {
        index: 0,
        item,
        seed: Uuid::new_v4(),
        completing: Vec::new(),
    };
    assert_eq!(
        change.describe().unwrap().to_string(),
        "rtm: complete (A) 2026-10-30 Pay bill +Home @online due:2026-11-01 rec:w"
    );
}

#[test]
fn a_move_in_is_described_by_the_first_of_its_items() {
    let item = |line: &str| line.parse::<TodoItem>().unwrap();
    let change = Change::MoveIn {
        items: vec![item("One due:2026-12-24"), item("Two")],
        from: "Work".to_owned(),
        id: 1,
    };
    assert_eq!(
        change.describe().unwrap().to_string(),
        "rtm: move One due:2026-12-24 from Work"
    );
}

#[test]
fn a_move_in_of_no_items_is_not_described() {
    let change = Change::MoveIn {
        items: Vec::new(),
        from: "Work".to_owned(),
        id: 1,
    };
    assert!(change.describe().is_none());
}

/// A recurring item and its sub-item.
const CHECKLIST: &str = "Clean rec:1w uuid:00000000-0000-0000-0000-000000000001\n\
                         Vacuum sub:00000000-0000-0000-0000-000000000001\n";

#[test]
fn a_completion_redone_on_an_equal_list_makes_the_same_items() {
    let mut library = TodoLibrary::new("todo.txt".to_owned());
    library.items = CHECKLIST.lines().map(|l| l.parse().unwrap()).collect();
    let change = Change::Toggle {
        index: 0,
        item: library.items[0].clone(),
        seed: Uuid::new_v4(),
        completing: library.items.clone(),
    };
    let (mut first, mut again) = (library.clone(), library);
    assert!(change.redo(&mut first));
    assert!(change.redo(&mut again));
    assert_eq!(first.items.len(), 4);
    assert_eq!(first, again);
}

#[test]
fn a_completion_that_would_take_another_sub_item_is_not_redone() {
    let mut library = TodoLibrary::new("todo.txt".to_owned());
    library.items = CHECKLIST.lines().map(|l| l.parse().unwrap()).collect();
    let change = Change::Toggle {
        index: 0,
        item: library.items[0].clone(),
        seed: Uuid::new_v4(),
        completing: library.items.clone(),
    };
    let added = "Dust sub:00000000-0000-0000-0000-000000000001";
    library.items.push(added.parse().unwrap());
    let before = library.clone();
    assert!(!change.redo(&mut library));
    assert_eq!(library, before);
}

// Sync: scratch git remotes and clones on local paths, no network.

/// Lets the workers finish their jobs, closed repositories' included, and applies their results,
/// as the frames would.
fn wait(app: &mut App) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        app.sync_results();
        // A write that found the lock held is tried again by the next frames, as here.
        if !app.busy()
            && app.closing.is_empty()
            && !app.files.iter().any(|file| file.locked_out.is_some())
        {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the worker never finished"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// An app on `file`, connected as at startup, with its config in `dir`.
fn synced_app(dir: &Path, file: &Path) -> App {
    let mut app = bare_app(dir, Some(load_library(file).unwrap()));
    app.connect();
    wait(&mut app);
    app
}

fn worker(app: &App) -> Option<&Worker> {
    app.repo_of(app.file()?).map(|repo| &repo.worker)
}

fn status(app: &App) -> Option<&str> {
    app.repo_of(app.file()?)
        .and_then(|repo| repo.status.as_deref())
}

/// Queues a sync, as the timer or Sync now does.
fn sync(app: &mut App) {
    app.sync_now(Instant::now());
}

fn subjects(repo: &Path, count: usize) -> String {
    git(repo, &["log", &format!("-{count}"), "--format=%s"])
}

fn descriptions(app: &App) -> Vec<String> {
    let library = app.file().unwrap().library.as_ref().unwrap();
    library
        .items
        .iter()
        .map(|item| item.description.clone())
        .collect()
}

#[test]
fn opening_syncs_and_a_change_is_committed_at_once_and_pushed_by_the_next_sync() {
    let dir = remote_and_clones("sync push", "Alpha\n");
    push_from_b(&dir, "Alpha\nFrom b\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    assert_eq!(descriptions(&app), ["Alpha", "From b"]);

    app.new_item = "Call mom".to_owned();
    app.add_item();
    // Saved in the same frame, committed by the worker, not pushed.
    assert!(
        file_lines(&dir.join("a"))
            .iter()
            .any(|l| l.ends_with("Call mom"))
    );
    wait(&mut app);
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: add Call mom");
    assert_eq!(subjects(&dir.join("remote"), 1), "from b");

    sync(&mut app);
    wait(&mut app);
    assert_eq!(subjects(&dir.join("remote"), 1), "rtm: add Call mom");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_change_made_while_a_job_runs_shows_at_once_and_is_written_after_it() {
    let dir = remote_and_clones("sync busy", "Alpha\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    sync(&mut app);
    // Outstanding until its result is picked up, however fast the job itself is.
    app.toggle(0);
    app.new_item = "Call mom".to_owned();
    app.add_item();
    assert_eq!(descriptions(&app), ["Alpha", "Call mom"]);
    assert!(app.file().unwrap().library.as_ref().unwrap().items[0].done);
    assert_eq!(
        std::fs::read_to_string(dir.join("a/todo.txt")).unwrap(),
        "Alpha\n"
    );
    wait(&mut app);
    let lines = file_lines(&dir.join("a"));
    assert!(
        lines[0].starts_with("x ") && lines[1].ends_with("Call mom"),
        "{lines:?}"
    );
    assert_eq!(
        subjects(&dir.join("a"), 2),
        "rtm: add Call mom\nrtm: complete Alpha"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn changes_held_during_a_job_are_committed_one_at_a_time() {
    let dir = remote_and_clones("sync held one by one", "Alpha\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    sync(&mut app);
    app.toggle(0);
    app.new_item = "Call mom".to_owned();
    app.add_item();
    wait(&mut app);

    // The older commit holds the first change only.
    let first = git(&dir.join("a"), &["show", "HEAD~1:todo.txt"]);
    let [completed] = first.lines().collect::<Vec<_>>()[..] else {
        panic!("one line: {first:?}");
    };
    assert!(
        completed.starts_with("x ") && completed.ends_with("Alpha"),
        "{completed}"
    );
    let both = git(&dir.join("a"), &["show", "HEAD:todo.txt"]);
    assert!(both.ends_with("Call mom"), "{both}");
    assert_eq!(errors(&app), Vec::<&str>::new());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pending_change_is_redone_on_what_the_pull_brought() {
    let dir = remote_and_clones("sync replay", "Alpha\nBravo\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    push_from_b(&dir, "First\nAlpha\nBravo\n");
    sync(&mut app);
    app.toggle(1);
    wait(&mut app);
    assert_eq!(descriptions(&app), ["First", "Alpha", "Bravo"]);
    let lines = file_lines(&dir.join("a"));
    assert!(
        lines[2].starts_with("x ") && lines[2].ends_with("Bravo"),
        "{lines:?}"
    );
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: complete Bravo");
    assert_eq!(errors(&app), Vec::<&str>::new());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sub_items_added_while_a_pull_runs_are_written_after_it_under_one_uuid() {
    let dir = remote_and_clones("sync sub items", "Alpha\nBravo\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    push_from_b(&dir, "First\nAlpha\nBravo\n");
    sync(&mut app);
    app.start_sub_items(0);
    for text in ["One", "Two"] {
        app.new_item = text.to_owned();
        app.add_item();
    }
    wait(&mut app);

    // The pull moved the parent down a line.
    let uuid = app.library().unwrap().items[1].uuid.unwrap();
    let today = Local::now().date_naive();
    assert_eq!(
        file_lines(&dir.join("a")),
        [
            "First".to_owned(),
            format!("Alpha uuid:{uuid}"),
            "Bravo".to_owned(),
            format!("{today} One sub:{uuid}"),
            format!("{today} Two sub:{uuid}"),
        ]
    );
    assert_eq!(subjects(&dir.join("a"), 2), "rtm: add Two\nrtm: add One");
    assert_eq!(app.sub_item_parent(), Some(1));
    assert_eq!(errors(&app), Vec::<&str>::new());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pull_that_changed_the_parent_drops_the_sub_item_and_ends_the_mode() {
    let dir = remote_and_clones("sync sub items changed", "Alpha\nBravo\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    push_from_b(&dir, "Alpha, changed\nBravo\n");
    sync(&mut app);
    app.start_sub_items(0);
    app.new_item = "One".to_owned();
    app.add_item();
    wait(&mut app);

    assert_eq!(
        errors(&app),
        [
            "A sync changed or removed the item of a change made meanwhile, which was not applied: \
          rtm: add One"
        ]
    );
    assert_eq!(file_lines(&dir.join("a")), ["Alpha, changed", "Bravo"]);
    assert_eq!(app.sub_item_parent(), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pull_that_adds_a_sub_item_closes_the_question_and_completes_nothing() {
    let house = "House uuid:00000000-0000-0000-0000-000000000001";
    let vacuum = "Vacuum sub:00000000-0000-0000-0000-000000000001";
    let dust = "Dust sub:00000000-0000-0000-0000-000000000001";
    let dir = remote_and_clones("sync question", &format!("Bravo\n{house}\n{vacuum}\n"));
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    push_from_b(&dir, &format!("{house}\n{vacuum}\n{dust}\n"));
    sync(&mut app);
    // Pending while the pull runs, and dropped with its item: both notes are shown.
    app.toggle(0);
    app.toggle(1);
    assert!(app.modal_open());
    wait(&mut app);
    assert!(!app.modal_open());
    assert_eq!(
        errors(&app),
        [
            "A sync changed or removed the item of a change made meanwhile, which was not applied: \
          rtm: complete Bravo\nA sync changed this item or its sub-items; nothing was completed."
        ]
    );
    assert_eq!(file_lines(&dir.join("a")), [house, vacuum, dust]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pull_that_repeats_a_uuid_closes_the_question() {
    let house = "House uuid:00000000-0000-0000-0000-000000000001";
    let vacuum = "Vacuum sub:00000000-0000-0000-0000-000000000001";
    let plan = "Plan uuid:11111111-1111-4111-8111-111111111111";
    let copy = "Copy uuid:11111111-1111-4111-8111-111111111111";
    let dir = remote_and_clones(
        "sync question uuids",
        &format!("{house}\n{vacuum}\n{plan}\n"),
    );
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    push_from_b(&dir, &format!("{house}\n{vacuum}\n{plan}\n{copy}\n"));
    sync(&mut app);
    app.toggle(0);
    assert!(app.modal_open());
    wait(&mut app);
    assert!(!app.modal_open());
    assert_eq!(
        errors(&app),
        ["A sync changed this item or its sub-items; nothing was completed."]
    );
    assert_eq!(file_lines(&dir.join("a")), [house, vacuum, plan, copy]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_change_on_a_copy_made_while_a_pull_runs_is_written_after_it() {
    let dir = remote_and_clones("sync replay copies", CHECKLIST);
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    push_from_b(&dir, &format!("First\n{CHECKLIST}"));
    sync(&mut app);
    let today = Local::now().date_naive();
    app.toggle(0);
    app.answer_completion(true);
    // The copy of the sub-item, which the completion added.
    app.toggle(3);
    wait(&mut app);
    let lines = file_lines(&dir.join("a"));
    let [first, completed, vacuum, next, copy] = lines.as_slice() else {
        panic!("the pulled line and two added items: {lines:?}");
    };
    let original: Vec<&str> = CHECKLIST.lines().collect();
    assert_eq!(first, "First");
    assert_eq!(completed, &format!("x {today} {}", original[0]));
    assert_eq!(vacuum, &format!("x {today} {}", original[1]));
    let parent = next.parse::<TodoItem>().unwrap().uuid.unwrap();
    assert_eq!(copy, &format!("x {today} {today} Vacuum sub:{parent}"));
    assert_eq!(errors(&app), Vec::<&str>::new());
    assert_eq!(
        subjects(&dir.join("a"), 2),
        format!("rtm: complete {today} Vacuum\nrtm: complete Clean rec:1w")
    );
    let _ = std::fs::remove_dir_all(dir);
}

const REPEATED: &str = "Plan uuid:11111111-1111-4111-8111-111111111111\n\
                        Copy uuid:11111111-1111-4111-8111-111111111111\n";

const FIXED: &str = "Plan uuid:11111111-1111-4111-8111-111111111111\nCopy\n";

#[test]
fn the_fix_of_repeated_uuids_is_committed() {
    let dir = remote_and_clones("sync fix uuids", REPEATED);
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));

    app.apply(Change::RemoveRepeatedUuids);
    wait(&mut app);

    assert_eq!(
        file_lines(&dir.join("a")),
        FIXED.lines().collect::<Vec<_>>()
    );
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: remove repeated uuids");
    assert_eq!(errors(&app), Vec::<&str>::new());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_fix_of_a_link_cycle_is_committed() {
    let uuid = "11111111-1111-4111-8111-111111111111";
    let lines = format!("Plan uuid:{uuid} sub:{uuid}\n");
    let dir = remote_and_clones("sync fix cycles", &lines);
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));

    app.apply(Change::RemoveLinkCycles);
    wait(&mut app);

    assert_eq!(file_lines(&dir.join("a")), [format!("Plan uuid:{uuid}")]);
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: remove link cycles");
    assert_eq!(errors(&app), Vec::<&str>::new());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_fix_of_a_missing_parent_is_committed() {
    let uuid = "11111111-1111-4111-8111-111111111111";
    let lines = format!("Plan sub:{uuid}\n");
    let dir = remote_and_clones("sync fix parents", &lines);
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));

    app.apply(Change::RemoveMissingParents);
    wait(&mut app);

    assert_eq!(file_lines(&dir.join("a")), ["Plan"]);
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: remove missing parents");
    assert_eq!(errors(&app), Vec::<&str>::new());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_fix_pending_while_a_pull_brings_it_commits_nothing() {
    let dir = remote_and_clones("sync pulled fix", REPEATED);
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    push_from_b(&dir, FIXED);
    sync(&mut app);

    app.apply(Change::RemoveRepeatedUuids);
    wait(&mut app);

    assert_eq!(
        file_lines(&dir.join("a")),
        FIXED.lines().collect::<Vec<_>>()
    );
    assert_eq!(subjects(&dir.join("a"), 2), "from b\nstart");
    assert_eq!(errors(&app), Vec::<&str>::new());
    assert!(!status(&app).unwrap_or_default().contains("Not committed"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_automatic_archive_of_a_file_with_a_repeated_uuid_starts_no_check() {
    let dir = remote_and_clones(
        "sync blocked archive",
        &format!("{REPEATED}x 2020-01-02 2020-01-01 Old\n"),
    );
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    app.config.auto_archive = true;

    app.archive_due(Instant::now());

    assert!(!app.busy());
    let file = app.file().unwrap();
    assert!(file.archive_wait.is_none() && file.pending.is_empty());
    assert!(!dir.join("a/done.txt").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pending_change_whose_item_the_pull_changed_is_dropped_with_a_note() {
    let dir = remote_and_clones("sync dropped", "Alpha\nBravo\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    push_from_b(&dir, "Alpha\nBravo, renamed\n");
    sync(&mut app);
    app.toggle(1);
    wait(&mut app);
    assert_eq!(descriptions(&app), ["Alpha", "Bravo, renamed"]);
    assert!(!app.file().unwrap().library.as_ref().unwrap().items[1].done);
    assert!(
        app.file()
            .unwrap()
            .error
            .as_deref()
            .unwrap()
            .contains("rtm: complete Bravo")
    );
    assert_eq!(subjects(&dir.join("a"), 1), "from b");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pull_whose_push_fails_is_still_taken_in() {
    let dir = remote_and_clones("sync push fails", "Alpha\nBravo\nCharlie\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    let missing = dir.join("missing");
    git(
        &dir.join("a"),
        &[
            "remote",
            "set-url",
            "--push",
            "origin",
            missing.to_str().unwrap(),
        ],
    );
    push_from_b(&dir, "From b\nAlpha\nBravo\nCharlie\n");
    app.new_item = "Call mom".to_owned();
    app.add_item();
    wait(&mut app);
    sync(&mut app);
    wait(&mut app);
    assert!(
        status(&app).is_some_and(|s| s.starts_with("Not synced")),
        "{:?}",
        status(&app)
    );
    assert_eq!(
        descriptions(&app),
        ["From b", "Alpha", "Bravo", "Charlie", "Call mom"]
    );

    app.new_item = "Again".to_owned();
    app.add_item();
    wait(&mut app);
    assert_eq!(file_lines(&dir.join("a"))[0], "From b");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_edit_is_refused_when_a_pull_changed_its_item() {
    let dir = remote_and_clones("sync stale", "Alpha\nBravo\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    open_editor(&mut app, 1).line = "Bravo, edited here".to_owned();

    push_from_b(&dir, "Alpha\nBravo, edited there\n");
    sync(&mut app);
    wait(&mut app);
    app.save_edit();

    let form = app.editing.as_ref().expect("the dialog stays open");
    assert!(form.error.as_deref().unwrap().contains("changed"));
    assert_eq!(descriptions(&app), ["Alpha", "Bravo, edited there"]);
    assert_eq!(subjects(&dir.join("a"), 1), "from b");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_edit_follows_its_item_when_a_pull_renumbers() {
    let dir = remote_and_clones("sync renumber", "Alpha\nBravo\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    open_editor(&mut app, 1).line = "Bravo, edited".to_owned();

    push_from_b(&dir, "First\nAlpha\nBravo\n");
    sync(&mut app);
    wait(&mut app);
    app.save_edit();
    wait(&mut app);

    assert!(app.editing.is_none());
    assert_eq!(descriptions(&app), ["First", "Alpha", "Bravo, edited"]);
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: edit Bravo");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_picked_file_opens_while_a_sync_runs_and_the_first_still_commits() {
    let dir = remote_and_clones("sync dialog", "Alpha\n");
    std::fs::write(dir.join("other.txt"), "Other item\n").unwrap();
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    sync(&mut app);
    app.new_item = "Call mom".to_owned();
    app.add_item();

    dialog_returned(&mut app, Some(dir.join("other.txt")), App::open_file);
    app.dialog_result();
    assert!(app.dialog.is_none());
    assert_eq!(descriptions(&app), ["Other item"]);

    wait(&mut app);
    assert!(file_lines(&dir.join("a"))[1].ends_with(" Call mom"));
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: add Call mom");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn exit_commits_and_pushes() {
    let dir = remote_and_clones("sync exit", "Alpha\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    app.new_item = "Call mom".to_owned();
    app.add_item();
    eframe::App::on_exit(&mut app);
    // Exit waits for the commit; the last sync may outlast its limit on a loaded machine.
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: add Call mom");
    wait(&mut app);
    assert_eq!(subjects(&dir.join("remote"), 1), "rtm: add Call mom");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn exit_during_a_pull_redoes_pending_changes_on_it() {
    let dir = remote_and_clones("sync exit pull", "Alpha\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    push_from_b(&dir, "Alpha\nFrom b\n");
    sync(&mut app);
    app.new_item = "Call mom".to_owned();
    app.add_item();
    eframe::App::on_exit(&mut app);
    let lines = file_lines(&dir.join("a"));
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(lines[1], "From b");
    assert_eq!(subjects(&dir.join("a"), 2), "rtm: add Call mom\nfrom b");
    wait(&mut app);
    assert_eq!(
        subjects(&dir.join("remote"), 2),
        "rtm: add Call mom\nfrom b"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_interface)]
fn a_conflict_found_by_a_sync_closes_the_file(mobile: bool) {
    let dir = remote_and_clones("sync job conflict", "Alpha\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    app.mobile = mobile;
    // b changes the line before the app has pulled; the app then changes it too.
    push_from_b(&dir, "Alpha from b\n");
    open_editor(&mut app, 0).line = "Alpha from a".to_owned();
    app.save_edit();
    wait(&mut app);
    sync(&mut app);
    app.new_item = "Lost".to_owned();
    app.add_item();
    wait(&mut app);

    assert!(app.file().unwrap().library.is_none());
    let error = app.file().unwrap().error.as_deref().unwrap();
    let advice = if mobile {
        "Discard the local changes to sync it again."
    } else {
        "resolve them by hand"
    };
    assert!(error.contains(advice), "{error}");
    assert!(error.contains("One change"), "{error}");
    let root = resolve(&dir.join("a")).unwrap();
    assert_eq!(app.file().unwrap().conflict.as_ref().unwrap().root, root);
    assert!(worker(&app).is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_sync_is_due_once_the_interval_has_passed_and_never_with_0() {
    let dir = remote_and_clones("sync timer", "Alpha\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    let opened = app.repos.first().unwrap().last_sync;
    let minutes = |n: u64| Duration::from_secs(n * 60);

    app.tick(opened + minutes(9));
    assert!(!worker(&app).unwrap().syncing());
    app.tick(opened + minutes(10));
    assert!(worker(&app).unwrap().syncing());
    assert_eq!(app.repos.first().unwrap().last_sync, opened + minutes(10));
    wait(&mut app);

    app.config.sync_interval_minutes = 0;
    app.tick(opened + minutes(60 * 24));
    assert!(!worker(&app).unwrap().syncing());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sync_off_neither_commits_nor_pulls() {
    let dir = remote_and_clones("sync off", "Alpha\n");
    let mut app = bare_app(&dir, Some(load_library(&dir.join("a/todo.txt")).unwrap()));
    app.config.sync = false;
    app.connect();
    assert!(worker(&app).is_none());
    app.new_item = "Call mom".to_owned();
    app.add_item();
    assert_eq!(git(&dir.join("a"), &["log", "-1", "--format=%s"]), "start");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn outside_changes_are_committed_and_pushed_when_the_user_says_yes() {
    let dir = remote_and_clones("ask modified yes", "Alpha\n");
    std::fs::write(dir.join("a/todo.txt"), "Alpha\nBy hand\n").unwrap();
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    // Nothing is committed before the answer.
    assert_eq!(subjects(&dir.join("a"), 1), "start");
    assert!(matches!(
        app.file().unwrap().asking,
        Some((_, Question::Modified))
    ));

    app.handle_sync_answer(true);
    wait(&mut app);
    assert!(app.file().unwrap().asking.is_none());
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: commit outside changes");
    assert_eq!(
        subjects(&dir.join("remote"), 1),
        "rtm: commit outside changes"
    );
    assert_eq!(descriptions(&app), ["Alpha", "By hand"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn outside_changes_close_the_file_when_the_user_says_no() {
    let dir = remote_and_clones("ask modified no", "Alpha\n");
    std::fs::write(dir.join("a/todo.txt"), "Alpha\nBy hand\n").unwrap();
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    app.handle_sync_answer(false);
    assert!(app.file().unwrap().library.is_none() && worker(&app).is_none());
    assert!(
        app.file()
            .unwrap()
            .error
            .as_deref()
            .is_some_and(|e| e.contains("commit or revert them by hand"))
    );
    assert_eq!(subjects(&dir.join("a"), 1), "start");
    assert_eq!(
        std::fs::read_to_string(dir.join("a/todo.txt")).unwrap(),
        "Alpha\nBy hand\n"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_untracked_file_is_added_and_pushed_when_the_user_says_yes() {
    let dir = remote_and_clones("ask untracked yes", "Alpha\n");
    std::fs::write(dir.join("a/other.txt"), "Other\n").unwrap();
    let mut app = synced_app(&dir, &dir.join("a/other.txt"));
    assert!(matches!(
        app.file().unwrap().asking,
        Some((_, Question::Untracked))
    ));

    app.handle_sync_answer(true);
    wait(&mut app);
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: track other.txt");
    assert_eq!(subjects(&dir.join("remote"), 1), "rtm: track other.txt");
    assert!(worker(&app).is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_untracked_file_opens_without_sync_when_the_user_says_no() {
    let dir = remote_and_clones("ask untracked no", "Alpha\n");
    std::fs::write(dir.join("a/other.txt"), "Other\n").unwrap();
    let mut app = synced_app(&dir, &dir.join("a/other.txt"));
    app.handle_sync_answer(false);
    assert!(
        app.file().unwrap().library.is_some()
            && worker(&app).is_none()
            && app.file().unwrap().asking.is_none()
    );
    app.new_item = "Call mom".to_owned();
    app.add_item();
    assert_eq!(subjects(&dir.join("a"), 1), "start");

    // Asked again the next time the file opens.
    app.connect();
    wait(&mut app);
    assert!(matches!(
        app.file().unwrap().asking,
        Some((_, Question::Untracked))
    ));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_ignored_file_opens_without_sync_or_a_question() {
    let dir = remote_and_clones("ask ignored", "Alpha\n");
    std::fs::write(dir.join("a/.gitignore"), "other.txt\n").unwrap();
    std::fs::write(dir.join("a/other.txt"), "Other\n").unwrap();
    let app = synced_app(&dir, &dir.join("a/other.txt"));
    assert!(
        app.file().unwrap().library.is_some()
            && worker(&app).is_none()
            && app.file().unwrap().asking.is_none()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_untracked_file_in_a_conflicted_repository_opens_without_sync_or_a_question() {
    let dir = remote_and_clones("ask untracked conflict", "Alpha\n");
    push_from_b(&dir, "Alpha from b\n");
    std::fs::write(dir.join("a/todo.txt"), "Alpha from a\n").unwrap();
    git(&dir.join("a"), &["commit", "--quiet", "-am", "from a"]);
    let pull = std::process::Command::new("git")
        .current_dir(dir.join("a"))
        .args(["pull", "--quiet", "--rebase"])
        .output()
        .unwrap();
    assert!(!pull.status.success());
    std::fs::write(dir.join("a/other.txt"), "Other\n").unwrap();

    let app = synced_app(&dir, &dir.join("a/other.txt"));
    assert!(
        app.file().unwrap().library.is_some()
            && worker(&app).is_none()
            && app.file().unwrap().asking.is_none()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_new_file_in_a_repository_is_asked_about_and_added() {
    let dir = remote_and_clones("new file untracked", "Alpha\n");
    let mut app = bare_app(&dir, None);

    app.create_file(&dir.join("a/new.txt"));
    wait(&mut app);

    assert!(app.file().unwrap().library.is_some());
    assert_eq!(subjects(&dir.join("a"), 1), "start");
    assert!(matches!(
        app.file().unwrap().asking,
        Some((_, Question::Untracked))
    ));
    app.handle_sync_answer(true);
    wait(&mut app);
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: track new.txt");
    assert_eq!(status(&app), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_missing_tracked_file_is_never_asked_about() {
    let dir = remote_and_clones("ask missing", "Alpha\n");
    std::fs::remove_file(dir.join("a/todo.txt")).unwrap();
    let file = dir.join("a/todo.txt");
    let Place::Repo(key) = sync::place(&file, &AppConfig::default()) else {
        panic!("the file is in a repository");
    };
    assert!(matches!(
        sync::check(key.vcs, key.root, &file),
        Found::Repo(_)
    ));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sync_off_asks_nothing_about_outside_changes() {
    let dir = remote_and_clones("ask sync off", "Alpha\n");
    std::fs::write(dir.join("a/todo.txt"), "Alpha\nBy hand\n").unwrap();
    let mut app = bare_app(&dir, Some(load_library(&dir.join("a/todo.txt")).unwrap()));
    app.config.sync = false;
    app.connect();
    assert!(app.file().unwrap().asking.is_none() && worker(&app).is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_conflicted_repository_is_not_opened() {
    let dir = remote_and_clones("sync conflict", "Alpha\n");
    push_from_b(&dir, "Alpha from b\n");
    std::fs::write(dir.join("a/todo.txt"), "Alpha from a\n").unwrap();
    git(&dir.join("a"), &["commit", "--quiet", "-am", "from a"]);
    let pull = std::process::Command::new("git")
        .current_dir(dir.join("a"))
        .args(["pull", "--quiet", "--rebase"])
        .output()
        .unwrap();
    assert!(!pull.status.success());

    let app = synced_app(&dir, &dir.join("a/todo.txt"));
    assert!(app.file().unwrap().library.is_none());
    assert!(
        app.file()
            .unwrap()
            .error
            .as_deref()
            .unwrap()
            .contains("resolve them by hand")
    );
    let root = resolve(&dir.join("a")).unwrap();
    assert_eq!(app.file().unwrap().conflict.as_ref().unwrap().root, root);
    let _ = std::fs::remove_dir_all(dir);
}

// Several open files: one worker per repository, shared by its files. These tests open
// the files directly, as the session at startup does.

/// An app with `files` open, each connected as at startup, the first one shown.
fn app_on(dir: &Path, files: &[PathBuf]) -> App {
    let mut app = bare_app(dir, None);
    app.files = files
        .iter()
        .map(|file| OpenFile::loaded(load_library(file).unwrap(), None))
        .collect();
    app.connect_all();
    app.active = app.files.first().map(|file| file.path.clone());
    wait(&mut app);
    app
}

/// Adds `text` to the open file at `file`, as the quick-add does for the shown file.
fn add_to(app: &mut App, file: &Path, text: &str) {
    let shown = app.active.replace(resolve(file).unwrap());
    app.new_item = text.to_owned();
    app.add_item();
    app.active = shown;
}

/// A second tracked file, `a/work.txt`, pushed and pulled into `b`.
fn add_work_file(dir: &Path, lines: &str) {
    std::fs::write(dir.join("a/work.txt"), lines).unwrap();
    git(&dir.join("a"), &["add", "work.txt"]);
    git(&dir.join("a"), &["commit", "--quiet", "-m", "work"]);
    git(&dir.join("a"), &["push", "--quiet"]);
    git(&dir.join("b"), &["pull", "--quiet"]);
}

#[test]
fn two_files_in_one_repository_share_a_worker_commit_apart_and_sync_once() {
    let dir = remote_and_clones("sync two files", "Alpha\n");
    add_work_file(&dir, "Report\n");
    let mut app = app_on(&dir, &[dir.join("a/todo.txt"), dir.join("a/work.txt")]);
    assert_eq!(app.repos.len(), 1);

    add_to(&mut app, &dir.join("a/todo.txt"), "Call mom");
    add_to(&mut app, &dir.join("a/work.txt"), "Send invoice");
    wait(&mut app);
    assert_eq!(
        subjects(&dir.join("a"), 2),
        "rtm: add Send invoice\nrtm: add Call mom"
    );

    sync(&mut app);
    wait(&mut app);
    assert_eq!(
        subjects(&dir.join("remote"), 2),
        "rtm: add Send invoice\nrtm: add Call mom"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pull_reloads_only_the_files_it_changed() {
    let dir = remote_and_clones("sync reload one", "Alpha\n");
    add_work_file(&dir, "Report\n");
    let mut app = app_on(&dir, &[dir.join("a/todo.txt"), dir.join("a/work.txt")]);
    // Seen only in memory: a reload of this file would bring "Alpha" back.
    let first = app.files.first_mut().unwrap().library.as_mut().unwrap();
    first.items.first_mut().unwrap().description = "Not reloaded".to_owned();
    std::fs::write(dir.join("b/work.txt"), "Report\nFrom b\n").unwrap();
    git(&dir.join("b"), &["commit", "--quiet", "-am", "work from b"]);
    git(&dir.join("b"), &["push", "--quiet"]);

    sync(&mut app);
    wait(&mut app);

    let items: Vec<Vec<String>> = app
        .files
        .iter()
        .map(|file| {
            let library = file.library.as_ref().unwrap();
            library
                .items
                .iter()
                .map(|i| i.description.clone())
                .collect()
        })
        .collect();
    assert_eq!(items, [vec!["Not reloaded"], vec!["Report", "From b"]]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn files_in_two_repositories_sync_independently() {
    let one = remote_and_clones("sync repo one", "Alpha\n");
    let two = remote_and_clones("sync repo two", "Bravo\n");
    let mut app = app_on(&one, &[one.join("a/todo.txt"), two.join("a/todo.txt")]);
    assert_eq!(app.repos.len(), 2);

    add_to(&mut app, &one.join("a/todo.txt"), "In one");
    add_to(&mut app, &two.join("a/todo.txt"), "In two");
    wait(&mut app);
    sync(&mut app);
    wait(&mut app);

    assert_eq!(subjects(&one.join("remote"), 1), "rtm: add In one");
    assert_eq!(subjects(&two.join("remote"), 1), "rtm: add In two");
    let _ = std::fs::remove_dir_all(one);
    let _ = std::fs::remove_dir_all(two);
}

#[test]
fn a_conflict_closes_only_the_files_of_its_repository() {
    let one = remote_and_clones("sync conflict one", "Alpha\n");
    let two = remote_and_clones("sync conflict two", "Bravo\n");
    let mut app = app_on(&one, &[one.join("a/todo.txt"), two.join("a/todo.txt")]);
    push_from_b(&one, "Alpha from b\n");
    open_editor(&mut app, 0).line = "Alpha from a".to_owned();
    app.save_edit();
    wait(&mut app);

    sync(&mut app);
    wait(&mut app);

    let [closed, other] = app.files.as_slice() else {
        panic!("two files are open");
    };
    assert!(closed.library.is_none() && closed.repo.is_none());
    let error = closed.error.as_deref().unwrap();
    assert!(error.contains("resolve them by hand"), "{error}");
    assert!(other.library.is_some() && other.repo.is_some());
    assert_eq!(app.repos.len(), 1);
    assert_eq!(
        app.files.len(),
        2,
        "the closed file stays open, with its message"
    );
    let _ = std::fs::remove_dir_all(one);
    let _ = std::fs::remove_dir_all(two);
}

// The check on open runs on the repository's worker.

#[test]
fn a_change_made_during_the_check_on_open_waits_for_it() {
    let dir = remote_and_clones("check holds changes", "Alpha\n");
    let mut app = bare_app(&dir, Some(load_library(&dir.join("a/todo.txt")).unwrap()));
    app.connect();
    assert!(app.file().unwrap().checking);

    // The check's result is handled only by `sync_results`, so it is still running here.
    app.new_item = "Call mom".to_owned();
    app.add_item();
    assert_eq!(file_lines(&dir.join("a")), ["Alpha"]);

    wait(&mut app);
    assert!(!app.file().unwrap().checking);
    let lines = file_lines(&dir.join("a"));
    assert!(
        lines.last().is_some_and(|l| l.ends_with("Call mom")),
        "{lines:?}"
    );
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: add Call mom");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_joining_after_a_sync_was_queued_reads_what_it_pulled() {
    let dir = remote_and_clones("check rereads", "Alpha\n");
    add_work_file(&dir, "Report\n");
    let mut app = app_on(&dir, &[dir.join("a/todo.txt")]);
    std::fs::write(dir.join("b/work.txt"), "Report\nFrom b\n").unwrap();
    git(&dir.join("b"), &["commit", "--quiet", "-am", "work from b"]);
    git(&dir.join("b"), &["push", "--quiet"]);

    // A sync listing only todo.txt, then work.txt opens: its check waits behind that sync.
    sync(&mut app);
    let work = OpenFile::loaded(load_library(&dir.join("a/work.txt")).unwrap(), None);
    app.active = Some(work.path.clone());
    app.files.push(work);
    app.connect();
    app.new_item = "Mine".to_owned();
    app.add_item();
    wait(&mut app);

    let work = app.file().unwrap().library.as_ref().unwrap();
    let items: Vec<_> = work.items.iter().map(|i| i.description.as_str()).collect();
    assert_eq!(items, ["Report", "From b", "Mine"]);
    let on_disk = std::fs::read_to_string(dir.join("a/work.txt")).unwrap();
    assert!(on_disk.starts_with("Report\nFrom b\n"), "{on_disk}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_change_during_the_check_of_an_untracked_file_is_written_but_not_committed() {
    let dir = remote_and_clones("check untracked change", "Alpha\n");
    std::fs::write(dir.join("a/other.txt"), "Other\n").unwrap();
    let mut app = bare_app(&dir, Some(load_library(&dir.join("a/other.txt")).unwrap()));
    app.connect();
    app.new_item = "Call mom".to_owned();
    app.add_item();
    wait(&mut app);

    assert!(matches!(
        app.file().unwrap().asking,
        Some((_, Question::Untracked))
    ));
    let on_disk = std::fs::read_to_string(dir.join("a/other.txt")).unwrap();
    assert!(on_disk.contains("Call mom"), "{on_disk}");
    assert_eq!(subjects(&dir.join("a"), 1), "start");
    assert_eq!(git(&dir.join("a"), &["ls-files", "other.txt"]), "");
    let _ = std::fs::remove_dir_all(dir);
}

// Turning sync on or off in Settings.

/// Saves the Settings dialog with `sync` changed to `on`.
fn set_sync(app: &mut App, on: bool) {
    app.settings = Some(SettingsForm::new(&app.config));
    app.settings.as_mut().unwrap().sync = on;
    app.save_settings();
}

#[test]
fn turning_sync_off_stops_the_worker_once_it_is_idle() {
    let dir = remote_and_clones("settings sync off", "Alpha\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    set_sync(&mut app, false);
    app.reconnect_when_idle();
    assert!(worker(&app).is_none());
    assert!(!app.reconnect);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn turning_sync_off_waits_for_the_running_job() {
    let dir = remote_and_clones("settings sync busy", "Alpha\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    sync(&mut app);
    set_sync(&mut app, false);
    // Outstanding until its result is picked up, however fast the job itself is.
    app.reconnect_when_idle();
    assert!(worker(&app).is_some());
    wait(&mut app);
    app.reconnect_when_idle();
    assert!(worker(&app).is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn turning_sync_on_starts_the_worker() {
    let dir = remote_and_clones("settings sync on", "Alpha\n");
    let mut app = bare_app(&dir, Some(load_library(&dir.join("a/todo.txt")).unwrap()));
    app.config.sync = false;
    app.connect();
    assert!(worker(&app).is_none());
    set_sync(&mut app, true);
    app.reconnect_when_idle();
    assert!(worker(&app).is_some());
    // The remote is known once the check on open has run on the worker.
    wait(&mut app);
    assert!(worker(&app).is_some_and(Worker::has_remote));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_new_interval_keeps_the_worker() {
    let dir = remote_and_clones("settings interval", "Alpha\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    let last_sync = app.repos.first().unwrap().last_sync;
    app.settings = Some(SettingsForm::new(&app.config));
    app.settings.as_mut().unwrap().interval = 1;
    app.save_settings();
    assert!(!app.reconnect);
    app.reconnect_when_idle();
    assert!(worker(&app).is_some());
    assert_eq!(app.repos.first().unwrap().last_sync, last_sync);
    assert_eq!(app.config.sync_interval_minutes, 1);
    let _ = std::fs::remove_dir_all(dir);
}

// Closing tabs and questions in background tabs.

#[test]
fn closing_waits_for_the_repository_and_its_last_tab_pushes_once_more() {
    let dir = remote_and_clones("close pushes", "Alpha\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    let path = app.file().unwrap().path.clone();
    app.new_item = "Call mom".to_owned();
    app.add_item();

    app.close(&path);
    assert_eq!(app.files.len(), 1, "a commit is outstanding");
    wait(&mut app);
    app.close(&path);

    assert!(app.files.is_empty() && app.repos.is_empty());
    eframe::App::on_exit(&mut app);
    wait(&mut app);
    assert_eq!(subjects(&dir.join("remote"), 1), "rtm: add Call mom");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_closed_repository_is_let_go_once_its_last_sync_is_done() {
    let dir = remote_and_clones("close lets go", "Alpha\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    let path = app.file().unwrap().path.clone();

    app.close(&path);
    assert_eq!(app.closing.len(), 1);
    let deadline = Instant::now() + Duration::from_secs(60);
    while !app.closing.is_empty() {
        assert!(Instant::now() < deadline, "the last sync never finished");
        std::thread::sleep(Duration::from_millis(20));
        app.sync_results();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_question_in_a_background_tab_brings_it_to_front_without_writing_the_config() {
    let dir = remote_and_clones("question tab", "Alpha\n");
    std::fs::write(dir.join("a/other.txt"), "Other\n").unwrap();
    let mut app = app_on(&dir, &[dir.join("a/todo.txt"), dir.join("a/other.txt")]);
    assert!(app.file().unwrap().asking.is_none());

    app.show_question();

    assert!(matches!(
        app.file().unwrap().asking,
        Some((_, Question::Untracked))
    ));
    assert!(app.file().unwrap().path.ends_with("other.txt"));
    assert!(!dir.join("config.toml").exists());
    let _ = std::fs::remove_dir_all(dir);
}

// Moving an item to another open file.

fn key_of(app: &App, file: &Path) -> RepoKey {
    let file = resolve(file).unwrap();
    let open = app.files.iter().find(|open| open.is(&file)).unwrap();
    open.repo.clone().unwrap()
}

/// Shows the open file at `file` and moves its item at `index` to the open file at `target`.
fn move_to(app: &mut App, file: &Path, index: usize, target: &Path) {
    app.active = Some(resolve(file).unwrap());
    open_editor(app, index);
    app.move_item(&resolve(target).unwrap());
}

#[test]
fn a_moved_item_leaves_its_file_only_after_the_busy_target_is_written() {
    let one = remote_and_clones("move busy one", "Alpha\nBravo\n");
    let two = remote_and_clones("move busy two", "Report\n");
    let (source, target) = (one.join("a/todo.txt"), two.join("a/todo.txt"));
    let mut app = app_on(&one, &[source.clone(), target.clone()]);
    app.sync_repo(&key_of(&app, &target), Instant::now());

    move_to(&mut app, &source, 1, &target);
    assert_eq!(file_lines(&one.join("a")), ["Alpha", "Bravo"]);
    assert_eq!(file_lines(&two.join("a")), ["Report"]);

    wait(&mut app);
    assert_eq!(file_lines(&one.join("a")), ["Alpha"]);
    let moved = file_lines(&two.join("a"));
    assert!(moved[1].ends_with("Bravo"), "{moved:?}");
    assert_eq!(subjects(&one.join("a"), 1), "rtm: move Bravo to todo.txt");
    assert_eq!(subjects(&two.join("a"), 1), "rtm: move Bravo from todo.txt");
    let _ = std::fs::remove_dir_all(one);
    let _ = std::fs::remove_dir_all(two);
}

#[test]
fn a_conflict_in_the_target_puts_the_moved_item_back() {
    let one = remote_and_clones("move conflict one", "Alpha\nBravo\n");
    let two = remote_and_clones("move conflict two", "Report\n");
    let (source, target) = (one.join("a/todo.txt"), two.join("a/todo.txt"));
    let mut app = app_on(&one, &[source.clone(), target.clone()]);
    push_from_b(&two, "Report from b\n");
    app.active = Some(resolve(&target).unwrap());
    open_editor(&mut app, 0).line = "Report from a".to_owned();
    app.save_edit();
    wait(&mut app);
    // The pull conflicts; the move's arriving half waits behind it.
    app.sync_repo(&key_of(&app, &target), Instant::now());

    app.active = Some(resolve(&source).unwrap());
    open_editor(&mut app, 1).line = "Bravo, renamed".to_owned();
    app.move_item(&resolve(&target).unwrap());
    wait(&mut app);

    let source_file = app.files.first().unwrap();
    let items: Vec<_> = source_file
        .library
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|i| i.description.as_str())
        .collect();
    assert_eq!(items, ["Alpha", "Bravo, renamed"]);
    let error = source_file.error.as_deref().unwrap();
    assert!(
        error.contains("Bravo") && error.contains("stays here"),
        "{error}"
    );
    // Written with the edit kept, and committed as an edit.
    assert_eq!(file_lines(&one.join("a")), ["Alpha", "Bravo, renamed"]);
    assert_eq!(subjects(&one.join("a"), 1), "rtm: edit Bravo");
    assert!(app.files.last().unwrap().library.is_none());
    let _ = std::fs::remove_dir_all(one);
    let _ = std::fs::remove_dir_all(two);
}

#[test]
fn a_pulled_uuid_in_the_target_puts_the_moved_item_back() {
    let uuid = "uuid:11111111-1111-4111-8111-111111111111";
    let one = remote_and_clones("move held one", &format!("Alpha\nBravo {uuid}\n"));
    let two = remote_and_clones("move held two", "Report\n");
    let (source, target) = (one.join("a/todo.txt"), two.join("a/todo.txt"));
    let mut app = app_on(&one, &[source.clone(), target.clone()]);
    push_from_b(&two, &format!("Report\nBravo from b {uuid}\n"));
    // The pull brings the uuid; the move's arriving half waits behind it.
    app.sync_repo(&key_of(&app, &target), Instant::now());

    move_to(&mut app, &source, 1, &target);
    wait(&mut app);

    assert_eq!(
        file_lines(&one.join("a")),
        ["Alpha".to_owned(), format!("Bravo {uuid}")]
    );
    assert_eq!(
        file_lines(&two.join("a")),
        ["Report".to_owned(), format!("Bravo from b {uuid}")]
    );
    let source_file = app.files.first().unwrap();
    let error = source_file.error.as_deref().unwrap();
    assert!(error.contains("stays here"), "{error}");
    assert_eq!(source_file.library.as_ref().unwrap().items.len(), 2);
    assert_eq!(subjects(&two.join("a"), 1), "from b");
    let _ = std::fs::remove_dir_all(one);
    let _ = std::fs::remove_dir_all(two);
}

#[test]
fn closing_the_target_after_its_write_still_lets_the_source_write() {
    let one = remote_and_clones("move close target", "Alpha\nBravo\n");
    let plain = temp_dir("move close target plain");
    std::fs::write(plain.join("work.txt"), "Report\n").unwrap();
    let (source, target) = (one.join("a/todo.txt"), plain.join("work.txt"));
    let mut app = app_on(&one, &[source.clone(), target.clone()]);
    // The source's repository is busy, so its half waits; the target, outside any, is written.
    app.sync_repo(&key_of(&app, &source), Instant::now());

    move_to(&mut app, &source, 1, &target);
    assert!(std::fs::read_to_string(&target).unwrap().contains("Bravo"));
    app.close(&resolve(&target).unwrap());
    assert_eq!(app.files.len(), 1);
    wait(&mut app);

    assert_eq!(file_lines(&one.join("a")), ["Alpha"]);
    assert!(std::fs::read_to_string(&target).unwrap().contains("Bravo"));
    let _ = std::fs::remove_dir_all(one);
    let _ = std::fs::remove_dir_all(plain);
}

#[test]
fn exit_during_a_move_writes_both_files() {
    let one = remote_and_clones("move exit one", "Alpha\nBravo\n");
    let two = remote_and_clones("move exit two", "Report\n");
    let (source, target) = (one.join("a/todo.txt"), two.join("a/todo.txt"));
    let mut app = app_on(&one, &[source.clone(), target.clone()]);
    app.sync_repo(&key_of(&app, &target), Instant::now());
    // The source's commit outlasts the 5 s exit limit, and the last sync is queued behind it on
    // the same worker: exit still waits for the commit.
    let hook = one.join("no hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\nsleep 6\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    move_to(&mut app, &source, 1, &target);
    eframe::App::on_exit(&mut app);

    assert_eq!(subjects(&one.join("a"), 1), "rtm: move Bravo to todo.txt");
    assert_eq!(subjects(&two.join("a"), 1), "rtm: move Bravo from todo.txt");
    assert_eq!(file_lines(&one.join("a")), ["Alpha"]);
    assert!(file_lines(&two.join("a"))[1].ends_with("Bravo"));
    // The last sync is held to the exit limit, which the slow commit has used up.
    wait(&mut app);
    assert_eq!(
        subjects(&one.join("remote"), 1),
        "rtm: move Bravo to todo.txt"
    );
    assert_eq!(
        subjects(&two.join("remote"), 1),
        "rtm: move Bravo from todo.txt"
    );
    let _ = std::fs::remove_dir_all(one);
    let _ = std::fs::remove_dir_all(two);
}

#[test]
fn dont_open_on_the_target_puts_the_moved_item_back() {
    let one = remote_and_clones("move dont open one", "Alpha\nBravo\n");
    let two = remote_and_clones("move dont open two", "Report\n");
    // An outside change: the target asks before it syncs.
    std::fs::write(two.join("a/todo.txt"), "Report\nBy hand\n").unwrap();
    let (source, target) = (one.join("a/todo.txt"), two.join("a/todo.txt"));
    let mut app = app_on(&one, &[source.clone(), target.clone()]);
    assert!(matches!(
        app.files.last().unwrap().asking,
        Some((_, Question::Modified))
    ));
    // A job keeps the target's repository busy, so the move's arriving half waits. (No sync runs
    // before the answer: the remote is not known yet.)
    let key = key_of(&app, &target);
    let repo = find_repo(&mut app.repos, Some(&key)).unwrap();
    repo.worker
        .check(key.root.clone(), resolve(&target).unwrap());

    move_to(&mut app, &source, 1, &target);
    app.active = Some(resolve(&target).unwrap());
    app.handle_sync_answer(false);
    wait(&mut app);

    let source_file = app.files.first().unwrap();
    let items: Vec<_> = source_file
        .library
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|i| i.description.as_str())
        .collect();
    assert_eq!(items, ["Alpha", "Bravo"]);
    assert_eq!(file_lines(&one.join("a")), ["Alpha", "Bravo"]);
    assert_eq!(file_lines(&two.join("a")), ["Report", "By hand"]);
    let _ = std::fs::remove_dir_all(one);
    let _ = std::fs::remove_dir_all(two);
}

#[test]
fn a_move_within_one_repository_commits_the_target_first() {
    let dir = remote_and_clones("move same repo", "Alpha\nBravo\n");
    add_work_file(&dir, "Report\n");
    let (source, target) = (dir.join("a/todo.txt"), dir.join("a/work.txt"));
    let mut app = app_on(&dir, &[source.clone(), target.clone()]);
    // Commit messages name the files by their tab labels.
    app.files.first_mut().unwrap().name = "Personal".to_owned();
    app.files.last_mut().unwrap().name = "Work".to_owned();

    move_to(&mut app, &source, 1, &target);
    wait(&mut app);

    assert_eq!(file_lines(&dir.join("a")), ["Alpha"]);
    let moved = std::fs::read_to_string(&target).unwrap();
    assert!(
        moved.lines().nth(1).is_some_and(|l| l.ends_with("Bravo")),
        "{moved}"
    );
    assert_eq!(
        subjects(&dir.join("a"), 2),
        "rtm: move Bravo to Work\nrtm: move Bravo from Personal"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_source_cannot_be_closed_until_its_moved_item_reached_the_target() {
    let one = remote_and_clones("move close source one", "Alpha\nBravo\n");
    let two = remote_and_clones("move close source two", "Report\n");
    let (source, target) = (one.join("a/todo.txt"), two.join("a/todo.txt"));
    let mut app = app_on(&one, &[source.clone(), target.clone()]);
    app.sync_repo(&key_of(&app, &target), Instant::now());
    let source = resolve(&source).unwrap();

    move_to(&mut app, &source, 1, &target);
    app.close(&source);
    assert_eq!(app.files.len(), 2, "the move still waits for the target");

    wait(&mut app);
    app.close(&source);
    assert_eq!(app.files.len(), 1);
    assert_eq!(file_lines(&one.join("a")), ["Alpha"]);
    let _ = std::fs::remove_dir_all(one);
    let _ = std::fs::remove_dir_all(two);
}

// Changes another program makes to an open synced file.

#[test]
fn a_committed_outside_change_is_reloaded_without_asking() {
    let dir = remote_and_clones("outside committed", "Alpha\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    // rtmcli or the MCP server: written and committed.
    std::fs::write(dir.join("a/todo.txt"), "Alpha\nFrom the CLI\n").unwrap();
    git(
        &dir.join("a"),
        &["commit", "--quiet", "-am", "rtm: add From the CLI"],
    );

    app.reload_changed();
    wait(&mut app);

    assert!(app.file().unwrap().asking.is_none());
    assert_eq!(descriptions(&app), ["Alpha", "From the CLI"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_uncommitted_outside_edit_is_asked_about_before_a_commit_takes_it() {
    let dir = remote_and_clones("outside uncommitted", "Alpha\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    // An editor: written, not committed.
    std::fs::write(dir.join("a/todo.txt"), "Alpha\nBy hand\n").unwrap();

    app.new_item = "Bravo".to_owned();
    app.add_item();
    wait(&mut app);

    assert!(matches!(
        app.file().unwrap().asking,
        Some((_, Question::Modified))
    ));
    // Nothing committed yet; the edit and the app's change are both kept, on disk too.
    assert_eq!(subjects(&dir.join("a"), 1), "start");
    assert_eq!(descriptions(&app), ["Alpha", "By hand", "Bravo"]);
    let lines = file_lines(&dir.join("a"));
    assert_eq!(&lines[..2], ["Alpha", "By hand"]);
    assert!(lines[2].ends_with("Bravo"), "{lines:?}");

    app.handle_sync_answer(true);
    wait(&mut app);
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: commit outside changes");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn another_rtm_process_between_its_save_and_commit_is_not_asked_about() {
    let dir = remote_and_clones("outside mid-write", "Alpha\n");
    let file = dir.join("a/todo.txt");
    let mut app = synced_app(&dir, &file);
    // rtmcli or the MCP server holds the lock from before its save until after its commit.
    let held = todotxt::WriteLock::acquire(&rtmsync::lock_target(&file)).unwrap();
    std::fs::write(&file, "Alpha\nFrom the CLI\n").unwrap();
    // The check is queued, and waits for the lock. Without it the check would run in this pause,
    // see the uncommitted write and ask; with it the result does not depend on the pause.
    app.reload_changed();
    std::thread::sleep(std::time::Duration::from_millis(500));
    git(
        &dir.join("a"),
        &["commit", "--quiet", "-am", "rtm: add From the CLI"],
    );
    drop(held);
    wait(&mut app);

    assert!(app.file().unwrap().asking.is_none());
    assert_eq!(descriptions(&app), ["Alpha", "From the CLI"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pull_waits_while_another_process_holds_the_lock() {
    let dir = remote_and_clones("sync lock", "Alpha\n");
    let file = dir.join("a/todo.txt");
    let mut app = synced_app(&dir, &file);
    push_from_b(&dir, "Alpha\nFrom b\n");
    let held = todotxt::WriteLock::acquire(&rtmsync::lock_target(&file)).unwrap();

    sync(&mut app);
    // Long enough for an unlocked pull to land.
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(file_lines(&dir.join("a")), ["Alpha"]);

    drop(held);
    wait(&mut app);
    assert_eq!(file_lines(&dir.join("a")), ["Alpha", "From b"]);
    assert_eq!(descriptions(&app), ["Alpha", "From b"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pull_waits_while_the_lock_is_held_in_the_apps_lock_directory() {
    let dir = remote_and_clones("sync lock supplied", "Alpha\n");
    let file = dir.join("a/todo.txt");
    let locks = todotxt::LockDir::Supplied(dir.join("locks"));
    let mut app = bare_app(&dir, Some(load_library(&file).unwrap()));
    app.locks = locks.clone();
    app.connect();
    wait(&mut app);
    push_from_b(&dir, "Alpha\nFrom b\n");
    let held = locks.acquire(&rtmsync::lock_target(&file)).unwrap();

    sync(&mut app);
    // Long enough for an unlocked pull to land.
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(file_lines(&dir.join("a")), ["Alpha"]);

    drop(held);
    wait(&mut app);
    assert_eq!(file_lines(&dir.join("a")), ["Alpha", "From b"]);
    assert_eq!(descriptions(&app), ["Alpha", "From b"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn exit_writes_once_a_job_waiting_for_the_same_lock_is_done() {
    let dir = remote_and_clones("sync lock exit", "Alpha\n");
    let file = dir.join("a/todo.txt");
    let mut app = synced_app(&dir, &file);
    let held = todotxt::WriteLock::acquire(&rtmsync::lock_target(&file)).unwrap();
    app.new_item = "Bravo".to_owned();
    app.add_item();
    // A timer sync queued meanwhile waits for the same lock in the worker.
    sync(&mut app);
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        drop(held);
    });

    // Far longer than the job takes, even on a loaded machine: writing only at the limit, without
    // the lock, would take all of it.
    let limit = std::time::Duration::from_secs(60);
    let start = Instant::now();
    eframe::App::on_exit(&mut app);
    wait(&mut app);
    releaser.join().unwrap();

    assert!(start.elapsed() < limit / 2);
    let lines = file_lines(&dir.join("a"));
    assert!(lines.len() == 2 && lines[1].ends_with("Bravo"), "{lines:?}");
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: add Bravo");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_exit_of_an_app_without_a_repository_is_done_at_once() {
    let dir = temp_dir("exit step none");
    let mut app = app_with(&dir, "Alpha\n");

    assert!(app.exit_step(Instant::now()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_exit_waits_for_the_last_sync_until_its_limit() {
    let dir = remote_and_clones("sync exit step", "Alpha\n");
    let file = dir.join("a/todo.txt");
    let mut app = synced_app(&dir, &file);
    // The sync queued by the exit waits in the worker for the lock.
    let held = todotxt::WriteLock::acquire(&rtmsync::lock_target(&file)).unwrap();

    assert!(!app.exit_step(Instant::now()));
    std::thread::sleep(std::time::Duration::from_millis(200));
    app.sync_results();
    assert!(!app.exit_step(Instant::now()));

    app.exit.as_mut().unwrap().sync_until = Some(Instant::now());
    assert!(app.exit_step(Instant::now()));

    drop(held);
    wait(&mut app);
    let _ = std::fs::remove_dir_all(dir);
}

// Archiving a synced file: the todo file and its archive in one commit.

const WITH_DONE: &str = "Buy milk\nx 2026-01-02 Pay rent\n";

/// The files the last commit of `repo` changed.
fn last_files(repo: &Path) -> String {
    git(repo, &["show", "--name-only", "--format=", "HEAD"])
}

fn archive(app: &mut App) {
    let path = app.active.clone().unwrap();
    app.archive(&path, Instant::now());
}

#[test]
fn archive_commits_the_file_and_its_archive_together() {
    let dir = remote_and_clones("archive commit", WITH_DONE);
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));

    archive(&mut app);
    wait(&mut app);
    let a = dir.join("a");
    assert_eq!(subjects(&a, 1), "rtm: archive Pay rent");
    assert_eq!(last_files(&a), "done.txt\ntodo.txt");
    assert_eq!(descriptions(&app), ["Buy milk"]);

    sync(&mut app);
    wait(&mut app);
    assert_eq!(subjects(&dir.join("remote"), 1), "rtm: archive Pay rent");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_archive_that_would_move_nothing_starts_no_check() {
    let held = "House uuid:00000000-0000-0000-0000-000000000001\n\
                x 2026-01-02 Oven sub:00000000-0000-0000-0000-000000000001\n";
    let dir = remote_and_clones("archive held only", held);
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));

    archive(&mut app);

    assert!(app.file().unwrap().archive_wait.is_none());
    wait(&mut app);
    assert!(!dir.join("a/done.txt").exists());
    assert_eq!(subjects(&dir.join("a"), 1), "start");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_archive_asked_for_during_a_job_is_written_after_it() {
    let dir = remote_and_clones("archive during job", WITH_DONE);
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));

    sync(&mut app);
    archive(&mut app);
    assert_eq!(
        std::fs::read_to_string(dir.join("a/todo.txt")).unwrap(),
        WITH_DONE
    );
    wait(&mut app);
    assert_eq!(
        std::fs::read_to_string(dir.join("a/todo.txt")).unwrap(),
        "Buy milk\n"
    );
    assert_eq!(subjects(&dir.join("a"), 1), "rtm: archive Pay rent");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_edited_archive_is_asked_about_before_archiving() {
    let dir = remote_and_clones("archive edited", WITH_DONE);
    let a = dir.join("a");
    std::fs::write(a.join("done.txt"), "x 2025-12-01 Old\n").unwrap();
    git(&a, &["add", "done.txt"]);
    git(&a, &["commit", "--quiet", "-m", "archive"]);
    std::fs::write(a.join("done.txt"), "x 2025-12-01 Old\nBy hand\n").unwrap();
    let mut app = synced_app(&dir, &a.join("todo.txt"));

    archive(&mut app);
    wait(&mut app);
    assert!(app.file().unwrap().archive_asking);
    app.answer_archive(false);
    wait(&mut app);
    assert!(!app.file().unwrap().archive_asking);
    assert_eq!(
        std::fs::read_to_string(a.join("todo.txt")).unwrap(),
        WITH_DONE
    );
    assert_eq!(subjects(&a, 1), "archive");

    archive(&mut app);
    wait(&mut app);
    app.answer_archive(true);
    wait(&mut app);
    assert_eq!(
        subjects(&a, 2),
        "rtm: archive Pay rent\nrtm: commit outside changes"
    );
    // The pull on open stashes the hand edit and puts it back, which Git for Windows checks
    // out with CRLF line endings.
    assert_eq!(
        std::fs::read_to_string(a.join("done.txt"))
            .unwrap()
            .replace("\r\n", "\n"),
        "x 2025-12-01 Old\nBy hand\nx 2026-01-02 Pay rent\n"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_ignored_archive_is_written_and_left_out_of_the_commit() {
    let dir = remote_and_clones("archive ignored", WITH_DONE);
    let a = dir.join("a");
    std::fs::write(a.join(".gitignore"), "done.txt\n").unwrap();
    git(&a, &["add", ".gitignore"]);
    git(&a, &["commit", "--quiet", "-m", "ignore"]);
    let mut app = synced_app(&dir, &a.join("todo.txt"));

    archive(&mut app);
    wait(&mut app);
    assert_eq!(subjects(&a, 1), "rtm: archive Pay rent");
    assert_eq!(last_files(&a), "todo.txt");
    assert_eq!(
        std::fs::read_to_string(a.join("done.txt")).unwrap(),
        "x 2026-01-02 Pay rent\n"
    );
    // The first archive created it; the archive settings' check finds it ignored.
    let path = app.active.clone().unwrap();
    app.open_archive_settings(&path);
    wait(&mut app);
    assert_eq!(app.archive_ignored_by(&path), Some("Git"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_archive_waits_while_the_todo_file_is_asked_about() {
    let dir = remote_and_clones("archive while asking", WITH_DONE);
    let a = dir.join("a");
    std::fs::write(a.join("todo.txt"), format!("{WITH_DONE}By hand\n")).unwrap();
    let mut app = synced_app(&dir, &a.join("todo.txt"));
    assert!(app.file().unwrap().asking.is_some());

    let cutoff = Local::now().date_naive();
    app.file_mut().unwrap().queue_archive(cutoff);
    app.flush();
    assert!(!a.join("done.txt").exists());

    app.handle_sync_answer(true);
    wait(&mut app);
    assert_eq!(
        subjects(&a, 2),
        "rtm: archive Pay rent\nrtm: commit outside changes"
    );
    assert_eq!(last_files(&a), "done.txt\ntodo.txt");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_archive_held_during_a_job_is_committed_after_the_change_held_with_it() {
    let dir = remote_and_clones("archive held", WITH_DONE);
    let a = dir.join("a");
    let mut app = synced_app(&dir, &a.join("todo.txt"));
    sync(&mut app);
    app.new_item = "Call mom".to_owned();
    app.add_item();
    archive(&mut app);
    wait(&mut app);

    assert_eq!(subjects(&a, 2), "rtm: archive Pay rent\nrtm: add Call mom");
    assert_eq!(last_files(&a), "done.txt\ntodo.txt");
    assert_eq!(
        git(&a, &["show", "--name-only", "--format=", "HEAD~1"]),
        "todo.txt"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn held_changes_stay_pending_when_the_file_cannot_be_written() {
    let dir = remote_and_clones("sync held read only", "Alpha\n");
    let file = dir.join("a/todo.txt");
    let mut app = synced_app(&dir, &file);
    sync(&mut app);
    app.toggle(0);
    app.new_item = "Call mom".to_owned();
    app.add_item();
    let original = read_only(&file);
    wait(&mut app);
    assert_eq!(app.file().unwrap().pending.len(), 2);
    assert_eq!(errors(&app).len(), 1, "{:?}", errors(&app));
    assert_eq!(file_lines(&dir.join("a")), ["Alpha"]);

    std::fs::set_permissions(&file, original).unwrap();
    app.flush();
    wait(&mut app);
    assert_eq!(
        subjects(&dir.join("a"), 2),
        "rtm: add Call mom\nrtm: complete Alpha"
    );
    assert!(app.file().unwrap().pending.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn exit_commits_held_changes_one_at_a_time_and_the_last_sync_pushes_them() {
    let dir = remote_and_clones("sync exit held", "Alpha\n");
    let mut app = synced_app(&dir, &dir.join("a/todo.txt"));
    sync(&mut app);
    app.toggle(0);
    app.new_item = "Call mom".to_owned();
    app.add_item();
    eframe::App::on_exit(&mut app);

    let expected = "rtm: add Call mom\nrtm: complete Alpha";
    assert_eq!(subjects(&dir.join("a"), 2), expected);
    wait(&mut app);
    assert_eq!(subjects(&dir.join("remote"), 2), expected);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn exit_behind_a_lock_held_for_good_writes_and_commits_held_changes_one_at_a_time() {
    let dir = remote_and_clones("sync exit held lock", "Alpha\n");
    let file = dir.join("a/todo.txt");
    // Without a remote the last sync does not wait for the lock.
    git(&dir.join("a"), &["remote", "remove", "origin"]);
    let mut app = synced_app(&dir, &file);
    let _held = todotxt::WriteLock::acquire(&rtmsync::lock_target(&file)).unwrap();
    for text in ["Bravo", "Charlie"] {
        app.new_item = text.to_owned();
        app.add_item();
    }
    assert_eq!(file_lines(&dir.join("a")), ["Alpha"]);

    let now = Instant::now();
    app.exit = Some(Exit {
        step: ExitStep::Lock,
        save_until: now + Duration::from_millis(300),
        ..Exit::new(now)
    });
    eframe::App::on_exit(&mut app);
    wait(&mut app);

    let lines = file_lines(&dir.join("a"));
    assert!(
        lines.len() == 3 && lines[1].ends_with("Bravo") && lines[2].ends_with("Charlie"),
        "{lines:?}"
    );
    assert_eq!(
        subjects(&dir.join("a"), 2),
        "rtm: add Charlie\nrtm: add Bravo"
    );
    let older = git(&dir.join("a"), &["show", "HEAD~1:todo.txt"]);
    assert!(older.ends_with("Bravo"), "{older}");
    assert!(!app.write_unlocked);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn exit_that_gets_the_lock_while_it_waits_commits_held_changes_one_at_a_time() {
    let dir = remote_and_clones("sync exit lock released", "Alpha\n");
    let file = dir.join("a/todo.txt");
    let mut app = synced_app(&dir, &file);
    let held = todotxt::WriteLock::acquire(&rtmsync::lock_target(&file)).unwrap();
    for text in ["Bravo", "Charlie"] {
        app.new_item = text.to_owned();
        app.add_item();
    }
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        drop(held);
    });

    eframe::App::on_exit(&mut app);
    wait(&mut app);
    releaser.join().unwrap();

    let expected = "rtm: add Charlie\nrtm: add Bravo";
    assert_eq!(subjects(&dir.join("a"), 2), expected);
    assert_eq!(subjects(&dir.join("remote"), 2), expected);
    let _ = std::fs::remove_dir_all(dir);
}
