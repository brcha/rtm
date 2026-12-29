//! The repositories' sections of the Files dialog, with the clones made without the app.

use super::support_tests::*;
use super::*;
use crate::config::RepoEntry;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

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
    assert!(harness.query_by_label_contains("b.txt in work").is_none());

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
