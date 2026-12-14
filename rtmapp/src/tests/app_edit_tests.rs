use super::support_tests::*;

#[test]
fn completing_a_recurring_item_saves_it_and_the_next_occurrence() {
    let dir = temp_dir("complete");
    // Strict recurrence, so the next due date follows the old one, not today.
    let mut app = app_with(&dir, "Pay rent due:2026-11-01 rec:+1w\n");

    app.toggle(0);

    assert_eq!(errors(&app), Vec::<&str>::new());
    let lines = file_lines(&dir);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].starts_with("x ") && lines[0].contains("due:2026-11-01"));
    assert!(!lines[1].starts_with("x ") && lines[1].contains("due:2026-11-08"));
    // The list matches the file.
    let on_disk = super::load_library(&dir.join("todo.txt")).unwrap();
    assert_eq!(
        app.file().unwrap().library.as_ref().unwrap().items,
        on_disk.items
    );
    // The next write keeps both lines as they were written.
    app.new_item = "Other".to_owned();
    app.add_item();
    assert_eq!(errors(&app), Vec::<&str>::new());
    assert_eq!(file_lines(&dir)[..2], lines[..]);
    assert!(!dir.join("config.toml").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn completing_an_item_with_a_pri_tag_gives_it_the_priority() {
    let dir = temp_dir("complete pri tag");
    let mut app = app_with(&dir, "Task pri:B\n");

    app.toggle(0);

    assert_eq!(errors(&app), Vec::<&str>::new());
    let library = app.file().unwrap().library.as_ref().unwrap();
    let on_disk = super::load_library(&dir.join("todo.txt")).unwrap();
    assert_eq!(library.items, on_disk.items);
    assert_eq!(library.items[0].priority.priority, Some(1));
    assert_eq!(library.items[0].description, "Task");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn uncompleting_clears_the_completion_date_on_disk() {
    let dir = temp_dir("uncomplete");
    let mut app = app_with(&dir, "x 2026-10-20 2026-10-19 Done thing\n");

    app.toggle(0);

    assert_eq!(errors(&app), Vec::<&str>::new());
    let lines = file_lines(&dir);
    assert_eq!(lines.len(), 1);
    assert!(!lines[0].starts_with("x ") && !lines[0].contains("2026-10-20"));
    assert!(lines[0].contains("2026-10-19 Done thing"), "{}", lines[0]);
    let _ = std::fs::remove_dir_all(dir);
}

const TREE: &str = "House uuid:00000000-0000-0000-0000-000000000001\n\
                    Kitchen sub:00000000-0000-0000-0000-000000000001\n\
                    x 2026-01-05 Garden sub:00000000-0000-0000-0000-000000000001\n\
                    Porch sub:00000000-0000-0000-0000-000000000001\n";

#[test]
fn completing_an_item_with_open_sub_items_asks_first() {
    let dir = temp_dir("complete tree");
    let mut app = app_with(&dir, TREE);
    let original: Vec<&str> = TREE.lines().collect();

    app.toggle(0);

    let Some(super::Change::Toggle { completing, .. }) = &app.file().unwrap().completion else {
        panic!("no question");
    };
    assert_eq!(completing.len(), 3);
    assert_eq!(file_lines(&dir), original);

    app.answer_completion(false);
    assert!(!app.modal_open());
    assert_eq!(file_lines(&dir), original);

    app.toggle(0);
    app.answer_completion(true);

    assert!(!app.modal_open());
    assert_eq!(errors(&app), Vec::<&str>::new());
    let today = chrono::Local::now().date_naive();
    assert_eq!(
        file_lines(&dir),
        [
            format!("x {today} {}", original[0]),
            format!("x {today} {}", original[1]),
            original[2].to_owned(),
            format!("x {today} {}", original[3]),
        ]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn completing_an_item_whose_sub_items_are_done_does_not_ask() {
    let dir = temp_dir("complete done tree");
    let mut app = app_with(
        &dir,
        "House uuid:00000000-0000-0000-0000-000000000001\n\
         x 2026-01-05 Kitchen sub:00000000-0000-0000-0000-000000000001\n",
    );

    app.toggle(0);

    assert!(!app.modal_open());
    assert!(
        file_lines(&dir)[0].starts_with("x "),
        "{:?}",
        file_lines(&dir)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn reopening_takes_the_parents_and_leaves_the_sub_items() {
    let dir = temp_dir("reopen tree");
    let house = "House uuid:00000000-0000-0000-0000-000000000001";
    let kitchen = "Kitchen sub:00000000-0000-0000-0000-000000000001";
    let mut app = app_with(
        &dir,
        &format!("x 2026-01-05 {house}\nx 2026-01-05 {kitchen}\n"),
    );

    app.toggle(1);
    assert_eq!(file_lines(&dir), [house, kitchen]);

    app.toggle(0);
    app.answer_completion(true);
    app.toggle(0);

    assert!(!app.modal_open());
    let lines = file_lines(&dir);
    assert_eq!(lines[0], house);
    assert!(lines[1].starts_with("x "), "{lines:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_with_repeated_uuids_is_not_asked_about() {
    let dir = temp_dir("complete repeated");
    let contents = "House uuid:00000000-0000-0000-0000-000000000001\n\
                    Copy uuid:00000000-0000-0000-0000-000000000001\n\
                    Kitchen sub:00000000-0000-0000-0000-000000000001\n";
    let mut app = app_with(&dir, contents);

    app.toggle(0);

    assert!(!app.modal_open());
    assert_eq!(file_lines(&dir), contents.lines().collect::<Vec<_>>());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_question_counts_the_open_sub_items() {
    assert_eq!(
        super::complete_title(1),
        "Complete this item and its 1 open sub-item?"
    );
    assert_eq!(
        super::complete_title(2),
        "Complete this item and its 2 open sub-items?"
    );
}

#[test]
fn toggling_an_index_past_the_end_changes_nothing() {
    let dir = temp_dir("past-end");
    let mut app = app_with(&dir, "Only item\n");

    app.toggle(1);

    assert_eq!(errors(&app), Vec::<&str>::new());
    assert_eq!(file_lines(&dir), ["Only item"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn adding_saves_the_trimmed_item_with_a_creation_date() {
    let dir = temp_dir("add");
    let mut app = app_with(&dir, "First\n");
    app.new_item = "  (B) Second +Proj due:2026-11-02  ".to_owned();

    app.add_item();

    assert_eq!(errors(&app), Vec::<&str>::new());
    assert_eq!(app.new_item, "");
    let today = chrono::Local::now().date_naive().format("%Y-%m-%d");
    assert_eq!(
        file_lines(&dir),
        [
            "First".to_owned(),
            format!("(B) {today} Second +Proj due:2026-11-02")
        ]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn adding_a_line_with_a_typed_link_tag_is_refused() {
    let dir = temp_dir("add link tag");
    let mut app = app_with(&dir, "First\n");

    for tag in [
        "uuid:00000000-0000-0000-0000-000000000001",
        "sub:00000000-0000-0000-0000-000000000001",
    ] {
        app.new_item = format!("Second {tag}");
        app.add_item();

        assert_eq!(
            app.error.as_deref(),
            Some(
                "Could not add the item: \
                 uuid: and sub: tags are set by linking items and cannot be typed"
            )
        );
        assert_eq!(app.new_item, format!("Second {tag}"));
        assert_eq!(file_lines(&dir), ["First"]);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn blank_input_adds_nothing() {
    let dir = temp_dir("blank");
    let mut app = app_with(&dir, "First\n");
    app.new_item = "   ".to_owned();

    app.add_item();

    assert_eq!(errors(&app), Vec::<&str>::new());
    assert_eq!(
        std::fs::read_to_string(dir.join("todo.txt")).unwrap(),
        "First\n"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn adding_without_a_file_is_an_error_and_writes_nothing() {
    let dir = temp_dir("no-file");
    let mut app = bare_app(&dir, None);
    app.new_item = "Task".to_owned();

    app.add_item();

    assert_eq!(app.error.as_deref(), Some("Please load a file first"));
    assert_eq!(app.new_item, "Task");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1); // only "sub"
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn saving_an_edit_writes_the_item_and_keeps_the_others() {
    let dir = temp_dir("edit");
    let mut app = app_with(&dir, "First\n(D) Second +Home\nThird\n");
    let form = open_editor(&mut app, 1);
    form.line = "(D) Second, edited +Home".into();
    form.due = "2026-11-02".into();

    app.save_edit();

    assert_eq!(errors(&app), Vec::<&str>::new());
    assert!(app.editing.is_none());
    assert_eq!(
        file_lines(&dir),
        ["First", "(D) Second, edited +Home due:2026-11-02", "Third"]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_invalid_edit_keeps_the_dialog_and_writes_nothing() {
    let dir = temp_dir("edit-invalid");
    let mut app = app_with(&dir, "First\n");
    open_editor(&mut app, 0).due = "tomorrow".into();

    app.save_edit();

    let form = app.editing.as_ref().expect("dialog stays open");
    assert_eq!(form.error.as_deref(), Some("Due date: expected YYYY-MM-DD"));
    assert_eq!(
        std::fs::read_to_string(dir.join("todo.txt")).unwrap(),
        "First\n"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A parent (index 2) with a sub-item before it and one after it, between two plain items.
const LINKED: &str = "First\n\
    Child A sub:5a1f3c2e-8d4b-4e6f-9a7c-1b2d3e4f5a6b\n\
    Parent uuid:5a1f3c2e-8d4b-4e6f-9a7c-1b2d3e4f5a6b\n\
    Child B sub:5a1f3c2e-8d4b-4e6f-9a7c-1b2d3e4f5a6b\n\
    Last\n";

#[test]
fn asking_to_delete_counts_the_sub_items() {
    let dir = temp_dir("ask-delete");
    let mut app = app_with(&dir, LINKED);
    assert_eq!(
        app.file().unwrap().library.as_ref().unwrap().item_count(),
        5
    );

    open_editor(&mut app, 2);
    app.ask_delete();
    assert_eq!(app.editing.as_ref().unwrap().confirm_delete, Some(2));

    open_editor(&mut app, 0);
    app.ask_delete();
    assert_eq!(app.editing.as_ref().unwrap().confirm_delete, Some(0));
    // Counting changes nothing.
    assert_eq!(
        app.file().unwrap().library.as_ref().unwrap().item_count(),
        5
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn deleting_removes_the_item_and_its_sub_items() {
    let dir = temp_dir("delete");
    let mut app = app_with(&dir, LINKED);
    assert_eq!(
        app.file().unwrap().library.as_ref().unwrap().item_count(),
        5
    );
    open_editor(&mut app, 2);

    app.delete_item();

    assert_eq!(errors(&app), Vec::<&str>::new());
    assert!(app.editing.is_none());
    assert_eq!(file_lines(&dir), ["First", "Last"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn deleting_a_plain_item_removes_only_it() {
    let dir = temp_dir("delete-plain");
    let mut app = app_with(&dir, "First\nSecond\nThird\n");
    open_editor(&mut app, 1);

    app.delete_item();

    assert_eq!(errors(&app), Vec::<&str>::new());
    assert!(app.editing.is_none());
    assert_eq!(file_lines(&dir), ["First", "Third"]);
    let _ = std::fs::remove_dir_all(dir);
}
