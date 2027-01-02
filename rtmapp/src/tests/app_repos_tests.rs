//! The repositories' sections of the Files dialog, with the clones made without the app.

use super::support_tests::*;
use super::*;
use crate::config::RepoEntry;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rstest::rstest;

fn entry_of(name: &str) -> RepoEntry {
    RepoEntry {
        name: name.to_owned(),
        url: format!("https://example.com/{name}.git"),
    }
}

/// The app with `mobile` on, a config naming `repos` and the Files dialog open.
fn repos_harness(dir: &Path, repos: &[&str]) -> Harness<'static, App> {
    let entries = repos.iter().map(|name| entry_of(name)).collect();
    let mut harness = harness(dir, "Alpha\n", |config| config.repos = entries);
    harness.state_mut().mobile = true;
    harness.run();
    open_dialog(&mut harness);
    harness
}

fn open_dialog(harness: &mut Harness<'_, App>) {
    open_menu(harness);
    entry(harness, "Files…").click();
    harness.run();
}

fn write_clone_file(dir: &Path, repo: &str, name: &str, contents: &str) -> PathBuf {
    let path = dir.join("repos").join(repo).join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, contents).unwrap();
    path
}

/// The names of the rows of each section, in the dialog's order.
fn sections(app: &App) -> Vec<(&str, Option<Vec<&str>>)> {
    (app.file_list.as_ref().unwrap().sections.iter())
        .map(|section| {
            let rows = section.rows.as_ref();
            let names = rows.map(|rows| rows.iter().map(|row| row.name.as_str()).collect());
            (section.name.as_str(), names)
        })
        .collect()
}

#[test]
fn each_repository_lists_the_todo_files_in_the_top_directory_of_its_clone() {
    let dir = temp_dir("ui-repos-list");
    for name in ["work.txt", "b.txt", "done.txt", "notes.md", "sub/inner.txt"] {
        write_clone_file(&dir, "work", name, "");
    }
    std::fs::create_dir_all(dir.join("repos").join("empty")).unwrap();
    let harness = repos_harness(&dir, &["work", "empty", "gone"]);

    assert_eq!(
        sections(harness.state()),
        [
            ("work", Some(vec!["b.txt", "work.txt"])),
            ("empty", Some(Vec::new())),
            ("gone", None),
        ]
    );
    harness.get_by_label("On this phone");
    harness.get_by_label("https://example.com/work.git");
    harness.get_by_label("No todo files yet.");
    // A clone that is not there takes no file, and listing it makes no directory.
    assert!(
        harness
            .query_by_role_and_label(Role::TextInput, "File name in gone")
            .is_none()
    );
    assert!(!dir.join("repos").join("gone").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_of_a_repository_opens_in_a_tab_and_its_row_then_closes_it() {
    let dir = temp_dir("ui-repos-open");
    let path = write_clone_file(&dir, "work", "b.txt", "Report\n");
    let mut harness = repos_harness(&dir, &["work"]);
    harness.get_by_role_and_label(Role::Button, "Remove b.txt in work");

    harness.get_by_role_and_label(Role::Button, "b.txt").click();
    harness.run();
    assert!(harness.state().file_list.is_none());
    assert_eq!(harness.state().active, Some(resolve(&path).unwrap()));
    harness.get_by_role_and_label(Role::Label, "Report");

    open_dialog(&mut harness);
    harness
        .get_by_role_and_label(Role::Button, "Close b.txt in work")
        .click();
    harness.run();
    assert_eq!(harness.state().files.len(), 1);
    assert!(path.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_is_created_in_the_clone_of_the_repository_whose_field_names_it() {
    let dir = temp_dir("ui-repos-create");
    std::fs::create_dir_all(dir.join("repos").join("work")).unwrap();
    let mut harness = repos_harness(&dir, &["work"]);

    let field = harness.get_by_role_and_label(Role::TextInput, "File name in work");
    field.focus();
    field.type_text("errands");
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "Create in work")
        .click();
    harness.run();

    let path = dir.join("repos").join("work").join("errands.txt");
    assert!(path.is_file());
    assert!(!dir.join("files").exists());
    assert_eq!(harness.state().active, Some(resolve(&path).unwrap()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_change_to_a_file_of_a_repository_reaches_the_remote() {
    let dir = remote_and_clones("ui-repos-sync", "Alpha\n");
    // `b` stands for the clone the app would have made.
    std::fs::create_dir(dir.join("repos")).unwrap();
    std::fs::rename(dir.join("b"), dir.join("repos").join("work")).unwrap();
    let mut harness = harness(&dir, "Alpha\n", |config| {
        config.repos = vec![entry_of("work")];
        config.sync = true;
    });
    harness.state_mut().mobile = true;
    settle(&mut harness);
    open_dialog(&mut harness);
    // The open file of the same name has a tab, not a button.
    harness
        .get_by_role_and_label(Role::Button, "todo.txt")
        .click();
    harness.run_steps(2);
    settle(&mut harness);

    harness.state_mut().new_item = "Beta".to_owned();
    harness.state_mut().add_item();
    harness.state_mut().sync_now(Instant::now());
    settle(&mut harness);

    assert!(git(&dir.join("remote"), &["show", "HEAD:todo.txt"]).contains("Beta"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_refused_name_keeps_the_focus_in_its_repositorys_field() {
    let dir = temp_dir("ui-repos-focus");
    std::fs::create_dir_all(dir.join("repos").join("work")).unwrap();
    let mut harness = repos_harness(&dir, &["work"]);

    let field = harness.get_by_role_and_label(Role::TextInput, "File name in work");
    field.focus();
    field.type_text(".hidden");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    harness.get_by_label("A file name cannot start with a dot.");
    assert!(
        harness
            .get_by_role_and_label(Role::TextInput, "File name in work")
            .is_focused()
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The app of `repos_harness`, once the default identity has been read and a setup can start.
fn setup_harness(dir: &Path, repos: &[&str]) -> Harness<'static, App> {
    let mut harness = repos_harness(dir, repos);
    wait_until(&mut harness, |app| app.identity.is_some());
    harness
}

fn click(harness: &mut Harness<'_, App>, button: &str) {
    harness.get_by_role_and_label(Role::Button, button).click();
    harness.run_steps(2);
}

fn setup<'h>(harness: &'h Harness<'_, App>) -> &'h SetupForm {
    harness.state().setup.as_ref().unwrap()
}

#[test]
fn the_name_follows_the_address_until_it_is_typed() {
    let dir = temp_dir("ui-repos-suggest");
    let mut harness = setup_harness(&dir, &[]);
    click(&mut harness, "Add repository…");

    type_into(
        &mut harness,
        "Repository address",
        "https://example.com/todo",
    );
    assert_eq!(setup(&harness).name, "todo");
    type_into(&mut harness, "Repository address", ".git");
    assert_eq!(setup(&harness).name, "todo");
    type_into(&mut harness, "Repository name", "-home");
    type_into(&mut harness, "Repository address", "/other");
    assert_eq!(setup(&harness).name, "todo-home");

    click(&mut harness, "Cancel");
    assert!(harness.state().setup.is_none());
    harness.get_by_label("No files yet.");

    // Escape drops the form and keeps the dialog, once the dialog has taken its new size.
    harness.run();
    click(&mut harness, "Add repository…");
    assert!(harness.state().setup.is_some());
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(harness.state().setup.is_none());
    assert!(harness.state().file_list.is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::no_address("", "todo", "Enter the repository's address.")]
#[case::a_separator("x", "a/b", "A repository name cannot contain / or \\.")]
#[case::a_dot("x", ".todo", "A repository name cannot start with a dot.")]
#[case::a_taken_name("x", "work", "There is a repository of that name already.")]
fn the_setup_form_says_why_it_cannot_clone(
    #[case] address: &str,
    #[case] name: &str,
    #[case] error: &str,
) {
    let dir = temp_dir("ui-repos-refused");
    let mut harness = setup_harness(&dir, &["work"]);
    click(&mut harness, "Add repository…");

    type_into(&mut harness, "Repository name", name);
    type_into(&mut harness, "Repository address", address);
    click(&mut harness, "Clone");

    harness.get_by_label(error);
    assert!(!setup(&harness).cloning);
    assert!(!dir.join("repos").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_repository_missing_from_the_phone_is_set_up_again_under_its_name() {
    let dir = temp_dir("ui-repos-again");
    let mut harness = setup_harness(&dir, &["work"]);
    harness.get_by_label("Not on this phone");

    click(&mut harness, "Set up work again");

    let form = setup(&harness);
    assert_eq!(
        (form.address.as_str(), form.name.as_str()),
        ("https://example.com/work.git", "work")
    );
    let name = harness.get_by_role_and_label(Role::TextInput, "Repository name");
    assert!(name.accesskit_node().is_disabled());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_setup_is_refused_while_the_config_could_not_be_read() {
    let dir = temp_dir("ui-repos-config");
    let mut harness = setup_harness(&dir, &[]);
    harness.state_mut().config_error = Some("broken".to_owned());
    click(&mut harness, "Add repository…");

    type_into(
        &mut harness,
        "Repository address",
        "https://example.com/todo",
    );
    click(&mut harness, "Clone");

    harness.get_by_label("The config could not be read, so the repository could not be saved.");
    assert!(!setup(&harness).cloning);
    let _ = std::fs::remove_dir_all(dir);
}

/// The desktop's backend cannot clone.
#[cfg(not(feature = "linked"))]
#[test]
fn a_clone_that_fails_stays_in_the_form_and_leaves_nothing_behind() {
    let dir = temp_dir("ui-repos-unavailable");
    let mut harness = setup_harness(&dir, &[]);
    click(&mut harness, "Add repository…");
    type_into(
        &mut harness,
        "Repository address",
        "https://example.com/todo",
    );
    type_into(&mut harness, "User name", "Ann");
    type_into(&mut harness, "User email", "ann@example.com");

    click(&mut harness, "Clone");
    wait_until(&mut harness, |app| {
        app.setup.as_ref().is_some_and(|form| !form.cloning)
    });

    let unavailable = rtmsync::clone("x", &dir.join("nowhere"), None).unwrap_err();
    harness.get_by_label(&unavailable.to_string());
    assert_eq!(setup(&harness).name, "todo");
    assert!(harness.state().config.repos.is_empty());
    assert!(!dir.join("repos").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::filling(false, "Clone")]
#[case::cloning(true, "Done")]
fn the_setup_forms_buttons_follow_its_fields(#[case] cloning: bool, #[case] button: &str) {
    let dir = temp_dir("ui-repos-height");
    let mut harness = setup_harness(&dir, &[]);
    click(&mut harness, "Add repository…");
    harness.state_mut().setup.as_mut().unwrap().cloning = cloning;
    // A spinner repaints every frame, so the dialog is given its frames to take its size.
    harness.run_steps(4);

    let field = harness.get_by_role_and_label(Role::TextInput, "User email");
    let gap = harness
        .get_by_role_and_label(Role::Button, button)
        .rect()
        .top()
        - field.rect().bottom();
    assert!((0.0..40.0).contains(&gap), "{gap} under the last field");
    let _ = std::fs::remove_dir_all(dir);
}

/// The clone of `name`, made by hand with one todo file.
fn clone_by_hand(dir: &Path, name: &str) -> PathBuf {
    let clone = dir.join("repos").join(name);
    std::fs::create_dir_all(&clone).unwrap();
    std::fs::write(clone.join("shared.txt"), "Alpha\n").unwrap();
    clone
}

fn removable(harness: &Harness<'_, App>, repo: &str) -> bool {
    let name = format!("Remove repository {repo}");
    let button = harness.get_by_role_and_label(Role::Button, &name);
    !button.accesskit_node().is_disabled()
}

/// Waits for the answer the question about a removal shows.
fn wait_for_check(harness: &mut Harness<'_, App>) {
    wait_until(harness, |app| {
        app.file_list.as_ref().is_some_and(|form| {
            !matches!(
                form.removing,
                Some(files::Removal::Repository { unpushed: None, .. })
            )
        })
    });
}

fn wait_for_removal(harness: &mut Harness<'_, App>) {
    wait_until(harness, |app| app.removing_repo.is_none());
}

#[rstest]
#[case::of_a_clone(true)]
#[case::of_a_missing_clone(false)]
fn a_repository_with_a_file_in_a_tab_cannot_be_removed(#[case] cloned: bool) {
    let dir = temp_dir("ui-repos-removable");
    if cloned {
        clone_by_hand(&dir, "work");
    }
    // A restored tab: of a missing clone it has no file to load.
    let path = resolve(&dir).unwrap().join("repos/work/shared.txt");
    let mut harness = harness(&dir, "Alpha\n", |config| {
        config.repos = vec![entry_of("work"), entry_of("other")];
        config.files.push(crate::config::FileEntry {
            path: path.to_string_lossy().into_owned(),
            ..Default::default()
        });
    });
    harness.state_mut().mobile = true;
    harness.run();

    open_dialog(&mut harness);

    assert!(!removable(&harness, "work"));
    assert!(removable(&harness, "other"));
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::on_a_phone(true)]
#[case::on_a_desktop(false)]
fn only_a_phone_names_a_missing_clones_file_by_its_repository(#[case] mobile: bool) {
    let dir = temp_dir("ui-repos-missing-line");
    let path = resolve(&dir).unwrap().join("repos/work/shared.txt");
    let mut harness = harness(&dir, "Alpha\n", |config| {
        config.repos = vec![entry_of("work")];
        config.files.push(crate::config::FileEntry {
            path: path.to_string_lossy().into_owned(),
            ..Default::default()
        });
    });
    harness.state_mut().mobile = mobile;
    harness.state_mut().switch(&path);
    harness.run();

    let line = "work:shared.txt is not on this phone. Set up its repository again under Files.";
    assert_eq!(harness.query_by_label(line).is_some(), mobile);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn cancel_and_escape_keep_a_repository() {
    let dir = temp_dir("ui-repos-remove-cancel");
    let clone = clone_by_hand(&dir, "work");
    let mut harness = repos_harness(&dir, &["work"]);

    click(&mut harness, "Remove repository work");
    harness.get_by_label("Remove work?");
    harness.get_by_label("https://example.com/work.git");
    harness.get_by_label(
        "The clone is deleted from this device. The remote repository is not touched.",
    );
    wait_for_check(&mut harness);
    click(&mut harness, "Cancel");
    harness.run();
    click(&mut harness, "Remove repository work");
    harness.key_press(egui::Key::Escape);
    harness.run();

    harness.get_by_role_and_label(Role::TextInput, "File name in work");
    assert!(clone.join("shared.txt").exists());
    assert_eq!(harness.state().config.repos.len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::of_a_clone(true)]
#[case::of_a_missing_clone(false)]
fn remove_takes_the_clone_and_its_entry_away(#[case] cloned: bool) {
    let dir = temp_dir("ui-repos-remove");
    let clone = dir.join("repos").join("work");
    if cloned {
        clone_by_hand(&dir, "work");
    }
    let mut harness = repos_harness(&dir, &["work", "other"]);

    click(&mut harness, "Remove repository work");
    wait_for_check(&mut harness);
    click(&mut harness, "Remove");
    wait_for_removal(&mut harness);
    harness.run();

    assert!(!clone.exists());
    assert_eq!(harness.state().config.repos, [entry_of("other")]);
    let saved = AppConfig::load(&dir.join("config.toml")).unwrap();
    assert_eq!(saved.repos, [entry_of("other")]);
    assert!(harness.query_by_label("work").is_none());
    assert!(harness.state().file_list.as_ref().unwrap().error.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn a_link_in_place_of_a_clone_is_not_followed() {
    let dir = temp_dir("ui-repos-remove-link");
    let target = dir.join("elsewhere");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("kept.txt"), "").unwrap();
    std::fs::create_dir_all(dir.join("repos")).unwrap();
    std::os::unix::fs::symlink(&target, dir.join("repos").join("work")).unwrap();
    let mut harness = repos_harness(&dir, &["work"]);

    click(&mut harness, "Remove repository work");
    wait_for_check(&mut harness);
    click(&mut harness, "Remove");
    wait_for_removal(&mut harness);

    let form = harness.state().file_list.as_ref().unwrap();
    let error = form.error.as_deref().unwrap();
    assert!(error.starts_with("Could not remove work: "), "{error}");
    assert!(target.join("kept.txt").exists());
    assert_eq!(harness.state().config.repos.len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

/// The desktop's backend cannot tell whether commits were pushed.
#[cfg(not(feature = "linked"))]
#[test]
fn a_repository_that_cannot_be_checked_says_so_before_its_removal() {
    let dir = temp_dir("ui-repos-remove-unchecked");
    clone_by_hand(&dir, "work");
    let mut harness = repos_harness(&dir, &["work"]);

    click(&mut harness, "Remove repository work");
    wait_for_check(&mut harness);

    harness.run_steps(2);
    let warning = "It could not be checked for commits that were never pushed: ";
    assert!(harness.query_by_label_contains(warning).is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_repository_cannot_be_removed_before_it_has_been_checked() {
    let dir = temp_dir("ui-repos-remove-checking");
    let mut harness = repos_harness(&dir, &["work"]);
    let form = harness.state_mut().file_list.as_mut().unwrap();
    form.removing = Some(files::Removal::Repository {
        name: "work".to_owned(),
        url: "https://example.com/work.git".to_owned(),
        unpushed: None,
    });
    harness.run();

    harness.get_by_label("Checking…");
    let remove = harness.get_by_role_and_label(Role::Button, "Remove");
    assert!(remove.accesskit_node().is_disabled());
    let _ = std::fs::remove_dir_all(dir);
}

/// Asks to remove `shared.txt` of the repository `work`.
fn ask_to_remove_its_file(harness: &mut Harness<'_, App>) {
    click(harness, "Remove shared.txt in work");
    harness.run();
}

#[test]
fn the_question_names_the_file_its_repository_and_its_archive() {
    let dir = temp_dir("ui-repos-file-question");
    let clone = clone_by_hand(&dir, "work");
    std::fs::write(clone.join("shared.done.txt"), "x Done\n").unwrap();
    let mut harness = repos_harness(&dir, &["work"]);

    ask_to_remove_its_file(&mut harness);

    harness.get_by_label("Remove shared.txt from work?");
    harness.get_by_label(
        "The file and its archive, shared.done.txt, are deleted from this device and, with the \
         next sync, from the repository and from every device that syncs with it. The repository \
         keeps their history.",
    );
    click(&mut harness, "Cancel");
    harness.run();
    harness.get_by_role_and_label(Role::Button, "Remove shared.txt in work");
    assert!(clone.join("shared.txt").exists());
    assert!(clone.join("shared.done.txt").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_of_a_repository_with_a_tab_has_close_instead_of_remove() {
    let dir = temp_dir("ui-repos-file-open");
    clone_by_hand(&dir, "work");
    let mut harness = repos_harness(&dir, &["work"]);
    click(&mut harness, "shared.txt");

    open_dialog(&mut harness);

    harness.get_by_role_and_label(Role::Button, "Close shared.txt in work");
    assert!(
        harness
            .query_by_label("Remove shared.txt in work")
            .is_none()
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The desktop's backend cannot commit a removal.
#[cfg(not(feature = "linked"))]
#[test]
fn a_file_whose_removal_cannot_be_committed_stays() {
    let dir = temp_dir("ui-repos-file-unavailable");
    let clone = clone_by_hand(&dir, "work");
    let mut harness = repos_harness(&dir, &["work"]);

    ask_to_remove_its_file(&mut harness);
    click(&mut harness, "Remove");
    wait_until(&mut harness, |app| app.removing_files.is_empty());

    let form = harness.state().file_list.as_ref().unwrap();
    let error = form.error.as_deref().unwrap();
    assert!(
        error.starts_with("Could not remove shared.txt: "),
        "{error}"
    );
    assert!(clone.join("shared.txt").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_removal_of_a_file_holds_back_the_removals_of_its_clone_only() {
    let dir = temp_dir("ui-repos-removal-under-way");
    clone_by_hand(&dir, "work");
    clone_by_hand(&dir, "home");
    let mut harness = repos_harness(&dir, &["work", "home"]);

    harness.state_mut().removing_files = vec!["work".to_owned()];
    harness.state_mut().read_files();
    harness.run();

    for (repo, free) in [("work", false), ("home", true)] {
        let name = format!("Remove shared.txt in {repo}");
        let file = harness.get_by_role_and_label(Role::Button, &name);
        assert_eq!(!file.accesskit_node().is_disabled(), free, "{repo}");
        assert_eq!(removable(&harness, repo), free, "{repo}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
