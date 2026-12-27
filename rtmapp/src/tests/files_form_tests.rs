use super::*;

use rstest::rstest;
use std::path::PathBuf;
use todotxt::TodoLibrary;

/// A fresh directory under the system temp dir; the name is unique, as tests share a process.
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rtmapp test {} {name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_name_gets_txt_when_it_lacks_it_and_loses_surrounding_spaces() {
    assert_eq!(new_name("work").unwrap(), "work.txt");
    assert_eq!(new_name("work.txt").unwrap(), "work.txt");
    assert_eq!(new_name("  work  ").unwrap(), "work.txt");
    assert_eq!(new_name("Work.TXT").unwrap(), "Work.TXT");
    assert_eq!(new_name("my list").unwrap(), "my list.txt");
}

#[rstest]
#[case::empty("", "Enter a name for the file.")]
#[case::spaces("   ", "Enter a name for the file.")]
#[case::slash("a/b", "A file name cannot contain / or \\.")]
#[case::backslash("a\\b", "A file name cannot contain / or \\.")]
#[case::dot(".", "A file name cannot start with a dot.")]
#[case::dots("..", "A file name cannot start with a dot.")]
#[case::extension_only(".txt", "A file name cannot start with a dot.")]
#[case::hidden(".hidden", "A file name cannot start with a dot.")]
fn a_name_that_cannot_be_a_todo_file_is_refused_with_its_reason(
    #[case] typed: &str,
    #[case] message: &str,
) {
    assert_eq!(new_name(typed).unwrap_err(), message, "{typed:?}");
}

#[rstest]
fn a_name_kept_for_archives_is_refused(
    #[values("done", "done.txt", "work.done", "work.done.txt")] typed: &str,
) {
    assert_eq!(
        new_name(typed).unwrap_err(),
        "done.txt and names ending in .done.txt are kept for archives.",
        "{typed:?}"
    );
}

#[rstest]
fn an_accepted_name_is_listed_and_its_archive_is_reserved(
    #[values("todo", "work", "Work.TXT", "my list", "a.done.b")] typed: &str,
) {
    let dir = temp_dir(&format!("ui-files-names {typed}"));
    let name = new_name(typed).unwrap();
    std::fs::write(dir.join(&name), "").unwrap();
    assert!(list(&dir).contains(&name), "{name}");
    let archive = TodoLibrary::new(dir.join(&name).to_string_lossy().into_owned())
        .archive_path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(reserved(&archive), "{archive}");
    // Not a todo file of its own: its archive is never listed.
    std::fs::write(dir.join(&archive), "").unwrap();
    assert!(!list(&dir).contains(&archive), "{archive}");
    // A case-insensitive file system would otherwise reuse the first spelling of `Work.TXT`.
    std::fs::remove_file(dir.join(&name)).unwrap();
    std::fs::remove_file(dir.join(&archive)).unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_list_holds_the_todo_files_only_and_in_order() {
    let dir = temp_dir("ui-files-form-list");
    for name in [
        "work.txt",
        "todo.txt",
        "done.txt",
        "work.done.txt",
        "notes.md",
    ] {
        std::fs::write(dir.join(name), "").unwrap();
    }
    std::fs::create_dir(dir.join("dir.txt")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("todo.txt"), dir.join("link.txt")).unwrap();

    assert_eq!(list(&dir), ["todo.txt", "work.txt"]);
    let missing: PathBuf = dir.join("missing");
    assert!(list(&missing).is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn create_makes_the_directory_and_replaces_nothing() {
    let dir = temp_dir("ui-files-form-create");
    let path = dir.join("files").join("work.txt");

    create(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
    std::fs::write(&path, "Alpha\n").unwrap();
    assert_eq!(create(&path).unwrap_err(), "work.txt already exists.");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Alpha\n");

    std::fs::create_dir(dir.join("files").join("dir.txt")).unwrap();
    assert_eq!(
        create(&dir.join("files").join("dir.txt")).unwrap_err(),
        "dir.txt already exists."
    );
    let _ = std::fs::remove_dir_all(dir);
}
