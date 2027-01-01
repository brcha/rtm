//! Setting up repositories through the Files dialog on the linked backend, from local remotes.

use super::access_tests::{dialog, locked_phone, phone_dir};
use super::support_tests::*;
use super::*;
use crate::config::{FileEntry, RepoEntry};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use rstest::rstest;
use rtmsync::Identity;

const ANN: (&str, &str) = ("Ann", "ann@example.com");

/// The app as on a phone, with sync on and the Files dialog open. The caller holds `config_home`.
fn phone(dir: &Path, config: impl FnOnce(&mut AppConfig)) -> Harness<'static, App> {
    let mut harness = harness(dir, "Local\n", |settings| {
        settings.sync = true;
        config(settings);
    });
    let app = harness.state_mut();
    app.mobile = true;
    app.own_identity = true;
    settle(&mut harness);
    open_dialog(&mut harness);
    harness
}

fn open_dialog(harness: &mut Harness<'_, App>) {
    open_menu(harness);
    entry(harness, "Files…").click();
    harness.run_steps(2);
    wait_until(harness, |app| app.identity.is_some());
}

fn click(harness: &mut Harness<'_, App>, button: &str) {
    harness.get_by_role_and_label(Role::Button, button).click();
    harness.run_steps(2);
}

/// Waits until the clone has succeeded or failed.
fn wait_for_clone(harness: &mut Harness<'_, App>) {
    wait_until(harness, |app| {
        app.setup.as_ref().is_none_or(|form| !form.cloning)
    });
}

/// Fills the form of a new repository at `address`, with `identity` in its fields when given.
fn fill_form(harness: &mut Harness<'_, App>, address: &Path, identity: Option<(&str, &str)>) {
    click(harness, "Add repository…");
    type_into(harness, "Repository address", address.to_str().unwrap());
    if let Some((name, email)) = identity {
        type_into(harness, "Commit name", name);
        type_into(harness, "Commit email", email);
    }
}

fn set_up(harness: &mut Harness<'_, App>, address: &Path, identity: Option<(&str, &str)>) {
    fill_form(harness, address, identity);
    click(harness, "Clone");
    wait_for_clone(harness);
}

fn error<'h>(harness: &'h Harness<'_, App>) -> Option<&'h str> {
    harness.state().setup.as_ref()?.error.as_deref()
}

/// Opens the file `name` from its repository's section and waits for its check and first sync.
fn open(harness: &mut Harness<'_, App>, name: &str) {
    click(harness, name);
    settle(harness);
}

fn add_and_sync(harness: &mut Harness<'_, App>, item: &str) {
    harness.state_mut().new_item = item.to_owned();
    harness.state_mut().add_item();
    harness.state_mut().sync_now(Instant::now());
    settle(harness);
}

/// The author of the newest commit of `repo`.
fn author(repo: &Path) -> String {
    git(repo, &["log", "--all", "-1", "--format=%an <%ae>"])
}

/// The identity section of the clone's own configuration, when it has one.
fn has_own_identity(clone: &Path) -> bool {
    std::fs::read_to_string(clone.join(".git").join("config"))
        .unwrap()
        .contains("[user]")
}

#[test]
fn a_repository_set_up_from_its_address_syncs_both_ways() {
    let _home = config_home();
    let dir = remote_and_clones("ui-clone-sync", "Alpha\n");
    let mut harness = phone(&dir, |_| {});

    set_up(&mut harness, &dir.join("remote"), Some(ANN));
    assert_eq!(error(&harness), None);
    harness.get_by_role_and_label(Role::Button, "todo.txt");
    let clone = dir.join("repos").join("remote");
    assert!(!has_own_identity(&clone));
    let saved = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert_eq!(
        saved.repos,
        [RepoEntry {
            name: "remote".to_owned(),
            url: dir.join("remote").to_str().unwrap().to_owned(),
        }]
    );

    open(&mut harness, "todo.txt");
    add_and_sync(&mut harness, "Beta");
    let pushed = git(&dir.join("remote"), &["show", "HEAD:todo.txt"]);
    assert!(pushed.contains("Beta"), "{pushed}");
    assert_eq!(author(&dir.join("remote")), "Ann <ann@example.com>");

    // What another device pushes reaches the app.
    let other = dir.join("b");
    git(&other, &["pull", "--quiet"]);
    let lines = std::fs::read_to_string(other.join("todo.txt")).unwrap();
    std::fs::write(other.join("todo.txt"), format!("{lines}Gamma\n")).unwrap();
    git(&other, &["commit", "--quiet", "-am", "Gamma"]);
    git(&other, &["push", "--quiet"]);
    harness.state_mut().sync_now(Instant::now());
    settle(&mut harness);
    harness.get_by_role_and_label(Role::Label, "Gamma");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_created_in_the_clone_of_an_empty_remote_reaches_it() {
    let _home = config_home();
    let dir = temp_dir("ui-clone-empty");
    std::fs::create_dir_all(dir.join("no hooks")).unwrap();
    git(&dir, &["init", "--quiet", "--bare", "empty"]);
    isolate(&dir.join("empty"), &dir);
    let mut harness = phone(&dir, |_| {});

    set_up(&mut harness, &dir.join("empty"), Some(ANN));
    harness.get_by_label("No todo files yet.");
    type_into(&mut harness, "File name in empty", "tasks");
    click(&mut harness, "Create in empty");
    settle(&mut harness);
    harness.state_mut().handle_sync_answer(true);
    settle(&mut harness);

    let pushed = git(
        &dir.join("empty"),
        &["log", "--all", "--name-only", "--format=%an"],
    );
    assert!(pushed.contains("tasks.txt"), "{pushed}");
    assert!(pushed.contains("Ann"), "{pushed}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_clone_of_a_wrong_address_stays_in_the_form_and_leaves_nothing_behind() {
    let _home = config_home();
    let dir = temp_dir("ui-clone-wrong");
    let mut harness = phone(&dir, |_| {});

    set_up(&mut harness, &dir.join("nowhere"), Some(ANN));

    let reason = error(&harness).unwrap().to_owned();
    harness.get_by_label(&reason);
    let form = harness.state().setup.as_ref().unwrap();
    assert_eq!(form.name, "nowhere");
    assert!(harness.state().config.repos.is_empty());
    assert!(!dir.join("repos").join("nowhere").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_config_that_cannot_be_saved_after_the_clone_says_so_in_the_dialog() {
    let _home = config_home();
    let dir = remote_and_clones("ui-clone-unsaved", "Alpha\n");
    let mut harness = phone(&dir, |_| {});
    fill_form(&mut harness, &dir.join("remote"), Some(ANN));
    // A directory in the config's place refuses the save.
    std::fs::remove_file(dir.join("config.toml")).unwrap();
    std::fs::create_dir(dir.join("config.toml")).unwrap();

    click(&mut harness, "Clone");
    wait_for_clone(&mut harness);

    harness.get_by_label_contains("Could not save the config");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_clone_goes_on_with_the_dialog_closed() {
    let _home = config_home();
    let dir = remote_and_clones("ui-clone-closed", "Alpha\n");
    let mut harness = phone(&dir, |_| {});
    fill_form(&mut harness, &dir.join("remote"), Some(ANN));

    harness.state_mut().files_outcome(files::Outcome::Clone);
    harness.state_mut().file_list = None;
    wait_until(&mut harness, |app| app.setup.is_none());

    open_dialog(&mut harness);
    harness.get_by_role_and_label(Role::Button, "todo.txt");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_clone_that_fails_with_the_dialog_closed_says_so_and_keeps_the_form() {
    let _home = config_home();
    let dir = temp_dir("ui-clone-closed-failed");
    let mut harness = phone(&dir, |_| {});
    fill_form(&mut harness, &dir.join("nowhere"), Some(ANN));

    harness.state_mut().files_outcome(files::Outcome::Clone);
    harness.state_mut().file_list = None;
    wait_for_clone(&mut harness);

    let line = harness.state().error.clone().unwrap();
    assert!(line.starts_with("Could not set up nowhere: "), "{line}");
    let reason = error(&harness).unwrap().to_owned();
    open_dialog(&mut harness);
    harness.get_by_label(&reason);
    harness.get_by_role_and_label(Role::TextInput, "Repository address");
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::the_default(None, "Dee <dee@example.com>")]
#[case::another(Some(ANN), "Ann <ann@example.com>")]
fn the_commits_of_a_new_clone_carry_the_chosen_identity(
    #[case] other: Option<(&str, &str)>,
    #[case] expected: &str,
) {
    let _home = config_home();
    let dee = Identity {
        name: "Dee".to_owned(),
        email: "dee@example.com".to_owned(),
    };
    rtmsync::set_default_identity(&dee).unwrap();
    let dir = remote_and_clones("ui-clone-identity", "Alpha\n");
    let mut harness = phone(&dir, |_| {});

    click(&mut harness, "Add repository…");
    let remote = dir.join("remote");
    type_into(&mut harness, "Repository address", remote.to_str().unwrap());
    if let Some((name, email)) = other {
        harness
            .get_by_label("Commit as Dee <dee@example.com>")
            .click();
        harness.run_steps(2);
        type_into(&mut harness, "Commit name", name);
        type_into(&mut harness, "Commit email", email);
    }
    click(&mut harness, "Clone");
    wait_for_clone(&mut harness);
    open(&mut harness, "todo.txt");
    add_and_sync(&mut harness, "Beta");

    assert_eq!(author(&remote), expected);
    let clone = dir.join("repos").join("remote");
    assert_eq!(has_own_identity(&clone), other.is_some());
    assert_eq!(rtmsync::default_identity().unwrap(), Some(dee));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_default_changed_in_settings_signs_the_next_commit_of_a_clone_that_uses_it() {
    let _home = config_home();
    let dir = remote_and_clones("ui-clone-settings", "Alpha\n");
    let mut harness = phone(&dir, |_| {});
    set_up(&mut harness, &dir.join("remote"), Some(ANN));
    open(&mut harness, "todo.txt");
    add_and_sync(&mut harness, "Beta");
    assert_eq!(author(&dir.join("remote")), "Ann <ann@example.com>");

    open_menu(&mut harness);
    entry(&harness, "Settings…").click();
    harness.run_steps(2);
    let settings = harness.state_mut().settings.as_mut().unwrap();
    let identity = settings.identity.as_mut().unwrap();
    assert_eq!(identity.name, "Ann");
    identity.name = "Bob".to_owned();
    identity.email = "bob@example.com".to_owned();
    // With the identity fields the dialog is taller than the window, and scrolls.
    let save = harness.get_by_role_and_label(Role::Button, "Save");
    save.scroll_to_me();
    harness.run_steps(4);
    click(&mut harness, "Save");
    wait_until(&mut harness, |_| {
        rtmsync::default_identity()
            .unwrap()
            .is_some_and(|identity| identity.name == "Bob")
    });
    add_and_sync(&mut harness, "Gamma");

    assert_eq!(author(&dir.join("remote")), "Bob <bob@example.com>");
    let _ = std::fs::remove_dir_all(dir);
}

/// Sets the repository up, commits an item in its file and closes the tab, then asks to remove it.
fn ask_after_a_commit(harness: &mut Harness<'_, App>, dir: &Path, pushed: bool) {
    set_up(harness, &dir.join("remote"), Some(ANN));
    open(harness, "todo.txt");
    if !pushed {
        std::fs::rename(dir.join("remote"), dir.join("moved away")).unwrap();
    }
    add_and_sync(harness, "Beta");
    let path = harness.state().active.clone().unwrap();
    harness.state_mut().close(&path);
    settle(harness);
    open_dialog(harness);
    click(harness, "Remove repository remote");
    wait_until(harness, |app| {
        app.file_list.as_ref().is_some_and(|form| {
            matches!(
                form.removing,
                Some(files::Removal::Repository {
                    unpushed: Some(_),
                    ..
                })
            )
        })
    });
    harness.run_steps(2);
}

#[rstest]
#[case::pushed(true)]
#[case::never_pushed(false)]
fn the_removal_warns_of_commits_never_pushed(#[case] pushed: bool) {
    let _home = config_home();
    let dir = remote_and_clones("ui-clone-unpushed", "Alpha\n");
    let mut harness = phone(&dir, |_| {});

    ask_after_a_commit(&mut harness, &dir, pushed);

    let warning = "It holds commits that were never pushed. They are lost with it.";
    assert_eq!(harness.query_by_label(warning).is_none(), pushed);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_removed_repository_leaves_the_remote_as_it_was() {
    let _home = config_home();
    let dir = remote_and_clones("ui-clone-removed", "Alpha\n");
    let mut harness = phone(&dir, |_| {});
    ask_after_a_commit(&mut harness, &dir, true);
    let remote_head = || git(&dir.join("remote"), &["rev-parse", "HEAD"]);
    let before = remote_head();

    click(&mut harness, "Remove");
    wait_until(&mut harness, |app| app.removing_repo.is_none());

    assert!(!harness.state().repos_dir().join("remote").exists());
    assert!(harness.state().config.repos.is_empty());
    assert_eq!(remote_head(), before);
    let _ = std::fs::remove_dir_all(dir);
}

/// Removes `name` from the repository set up from `remote` and waits for the answer.
fn remove_its_file(harness: &mut Harness<'_, App>, name: &str) {
    click(harness, &format!("Remove {name} in remote"));
    harness.run_steps(2);
    click(harness, "Remove");
    wait_until(harness, |app| app.removing_files.is_empty());
    settle(harness);
}

fn dialog_error<'h>(harness: &'h Harness<'_, App>) -> Option<&'h str> {
    harness.state().file_list.as_ref()?.error.as_deref()
}

/// A remote holding `todo.txt`, its archive and `other.txt`.
fn remote_with_two_files(name: &str) -> PathBuf {
    let dir = remote_and_clones(name, "Alpha\n");
    let seed = dir.join("a");
    std::fs::write(seed.join("done.txt"), "x Done\n").unwrap();
    std::fs::write(seed.join("other.txt"), "Other\n").unwrap();
    git(&seed, &["add", "done.txt", "other.txt"]);
    git(&seed, &["commit", "--quiet", "-m", "more"]);
    git(&seed, &["push", "--quiet"]);
    dir
}

#[test]
fn a_removed_file_and_its_archive_leave_the_clone_and_the_remote() {
    let _home = config_home();
    let dir = remote_with_two_files("ui-clone-file-removed");
    let mut harness = phone(&dir, |_| {});
    set_up(&mut harness, &dir.join("remote"), Some(ANN));
    open(&mut harness, "other.txt");
    open_dialog(&mut harness);

    remove_its_file(&mut harness, "todo.txt");

    let clone = harness.state().repos_dir().join("remote");
    assert!(!clone.join("todo.txt").exists());
    assert!(!clone.join("done.txt").exists());
    assert_eq!(dialog_error(&harness), None);
    let remote = dir.join("remote");
    let files = git(&remote, &["ls-tree", "--name-only", "HEAD"]);
    assert_eq!(files, "other.txt");
    let message = git(&remote, &["log", "-1", "--format=%s"]);
    assert_eq!(message, "rtm: remove todo.txt");

    // The clone's other file, open in a tab, still syncs.
    harness.state_mut().file_list = None;
    add_and_sync(&mut harness, "Beta");
    assert!(git(&remote, &["show", "HEAD:other.txt"]).contains("Beta"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_that_was_never_committed_is_removed_without_a_commit() {
    let _home = config_home();
    let dir = remote_and_clones("ui-clone-file-untracked", "Alpha\n");
    let mut harness = phone(&dir, |_| {});
    set_up(&mut harness, &dir.join("remote"), Some(ANN));
    let new = harness.state().repos_dir().join("remote").join("new.txt");
    std::fs::write(&new, "").unwrap();
    harness.state_mut().read_files();
    harness.run_steps(2);
    let commits = || git(&dir.join("remote"), &["rev-list", "--count", "HEAD"]);
    let before = commits();

    remove_its_file(&mut harness, "new.txt");

    assert!(!new.exists());
    assert_eq!(dialog_error(&harness), None);
    assert_eq!(commits(), before);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_removal_that_cannot_sync_says_so_and_the_repository_then_warns() {
    let _home = config_home();
    let dir = remote_and_clones("ui-clone-file-unsynced", "Alpha\n");
    let mut harness = phone(&dir, |_| {});
    set_up(&mut harness, &dir.join("remote"), Some(ANN));
    std::fs::rename(dir.join("remote"), dir.join("moved away")).unwrap();

    remove_its_file(&mut harness, "todo.txt");

    let clone = harness.state().repos_dir().join("remote");
    assert!(!clone.join("todo.txt").exists());
    let error = dialog_error(&harness).unwrap();
    let said = "todo.txt was removed from remote, but not synced: ";
    assert!(error.starts_with(said), "{error}");

    click(&mut harness, "Remove repository remote");
    let warning = "It holds commits that were never pushed. They are lost with it.";
    wait_until(&mut harness, |app| {
        app.file_list.as_ref().is_some_and(|form| {
            matches!(
                form.removing,
                Some(files::Removal::Repository {
                    unpushed: Some(_),
                    ..
                })
            )
        })
    });
    harness.run_steps(2);
    harness.get_by_label(warning);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_restored_tab_reads_its_file_once_the_repository_is_set_up_again() {
    let _home = config_home();
    let dir = remote_and_clones("ui-clone-again", "Alpha\n");
    let path = resolve(&dir).unwrap().join("repos/remote/todo.txt");
    let mut harness = phone(&dir, |config| {
        config.repos = vec![RepoEntry {
            name: "remote".to_owned(),
            url: dir.join("remote").to_str().unwrap().to_owned(),
        }];
        config.files.push(FileEntry {
            path: path.to_string_lossy().into_owned(),
            ..FileEntry::default()
        });
    });

    click(&mut harness, "Set up remote again");
    type_into(&mut harness, "Commit name", ANN.0);
    type_into(&mut harness, "Commit email", ANN.1);
    click(&mut harness, "Clone");
    wait_for_clone(&mut harness);
    open(&mut harness, "todo.txt");

    assert_eq!(harness.state().active, Some(path));
    harness.get_by_role_and_label(Role::Label, "Alpha");
    add_and_sync(&mut harness, "Beta");
    let pushed = git(&dir.join("remote"), &["show", "HEAD:todo.txt"]);
    assert!(pushed.contains("Beta"), "{pushed}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_conflict_in_a_clone_is_discarded_for_the_remotes_lines() {
    let _home = config_home();
    let dir = remote_and_clones("ui-clone-conflict", "Alpha\n");
    let mut harness = phone(&dir, |_| {});
    set_up(&mut harness, &dir.join("remote"), Some(ANN));
    open(&mut harness, "todo.txt");
    let clone = dir.join("repos").join("remote");

    push_from_b(&dir, "Alpha from b\n");
    open_editor(harness.state_mut(), 0).line = "Alpha from the phone".to_owned();
    harness.state_mut().save_edit();
    settle(&mut harness);
    harness.state_mut().sync_now(Instant::now());
    settle(&mut harness);
    assert!(harness.state().library().is_none());
    let remote = git(&dir.join("remote"), &["rev-parse", "HEAD"]);

    click(&mut harness, "Discard local changes…");
    click(&mut harness, "Discard");
    wait_until(&mut harness, |app| app.discarding.is_none());
    settle(&mut harness);

    assert_eq!(rows(&harness), ["Alpha from b"]);
    assert_eq!(git(&clone, &["rev-parse", "HEAD"]), remote);
    assert_eq!(git(&dir.join("remote"), &["rev-parse", "HEAD"]), remote);
    let _ = std::fs::remove_dir_all(dir);
}

/// The file and the removal are this backend's, so the lock's part in them is tested here.
#[rstest]
#[case::accepted(true, true, None)]
#[case::dismissed(true, false, Some("unlock needed. Sync now asks for it."))]
#[case::no_screen_lock(false, false, Some(access::NO_SCREEN_LOCK))]
fn removing_a_file_opens_the_lock_to_push_and_removes_it_either_way(
    #[case] secure: bool,
    #[case] accepts: bool,
    #[case] why: Option<&str>,
) {
    let _home = config_home();
    let dir = phone_dir("ui-access-remove");
    let work = dir.join("repos").join("work");
    std::fs::write(work.join("extra.txt"), "Gamma\n").unwrap();
    git(&work, &["add", "extra.txt"]);
    git(&work, &["commit", "--quiet", "-m", "extra"]);
    git(&work, &["push", "--quiet"]);
    let phone = locked_phone(&dir);
    let mut harness = dialog(&dir, Some(&phone));
    {
        let mut switches = phone.switches();
        switches.secure = secure;
        switches.accepts = accepts;
    }
    harness
        .state_mut()
        .remove_repository_file("work".to_owned(), "extra.txt".to_owned());
    wait_until(&mut harness, |app| app.removing_files.is_empty());
    assert!(!work.join("extra.txt").exists());
    let remote = git(&dir.join("remote"), &["ls-tree", "--name-only", "HEAD"]);
    assert_eq!(remote.contains("extra.txt"), why.is_some(), "{remote}");
    let line = why.map(|why| format!("extra.txt was removed from work, but not synced: {why}"));
    let shown = harness.state().file_list.as_ref().unwrap().error.clone();
    assert_eq!(shown, line);
    let _ = std::fs::remove_dir_all(dir);
}
