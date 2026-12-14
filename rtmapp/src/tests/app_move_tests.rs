use super::support_tests::*;
use super::*;

const PARENT: &str = "11111111-1111-4111-8111-111111111111";
const CHILD: &str = "22222222-2222-4222-8222-222222222222";

/// An app on `todo.txt` (`todo`, shown) and `work.txt` (`work`) in `dir`, both loaded, no sync.
/// Returns the app and the canonical path of `work.txt`.
fn two_files(dir: &Path, todo: &str, work: &str) -> (App, PathBuf) {
    let mut app = app_with(dir, todo);
    std::fs::write(dir.join("work.txt"), work).unwrap();
    let work = OpenFile::loaded(load_library(&dir.join("work.txt")).unwrap(), None);
    let path = work.path.clone();
    app.files.push(work);
    (app, path)
}

fn lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn an_item_moves_to_the_other_file() {
    let dir = temp_dir("move simple");
    let (mut app, work) = two_files(&dir, "Alpha\nBravo\n", "Report\n");

    open_editor(&mut app, 1);
    app.move_item(&work);

    assert!(app.editing.is_none());
    assert_eq!(file_lines(&dir), ["Alpha"]);
    // As it was: no creation date added on the way.
    assert_eq!(lines(&work), ["Report", "Bravo"]);
    assert!(app.delivered.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_second_of_two_identical_lines_is_the_one_moved() {
    let dir = temp_dir("move twice");
    let (mut app, work) = two_files(&dir, "Call dentist\nOther\nCall dentist\n", "Report\n");

    open_editor(&mut app, 2);
    app.move_item(&work);

    assert_eq!(file_lines(&dir), ["Call dentist", "Other"]);
    assert_eq!(lines(&work), ["Report", "Call dentist"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_item_moves_with_its_sub_items() {
    let dir = temp_dir("move sub-items");
    let todo =
        format!("Plan the trip uuid:{PARENT}\nOther\nBook the hotel uuid:{CHILD} sub:{PARENT}\n");
    let (mut app, work) = two_files(&dir, &todo, "Report\n");

    open_editor(&mut app, 0);
    app.move_item(&work);

    assert_eq!(file_lines(&dir), ["Other"]);
    let moved = lines(&work);
    assert_eq!(moved.len(), 3, "{moved:?}");
    assert!(moved[1].contains("Plan the trip"), "{moved:?}");
    assert!(
        moved[2].contains("Book the hotel") && moved[2].contains(PARENT),
        "{moved:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_target_holding_a_moved_uuid_refuses_the_move() {
    let todo = [
        format!("Plan the trip uuid:{PARENT}"),
        format!("Book the hotel uuid:{CHILD} sub:{PARENT}"),
    ];
    for (name, held) in [("item", PARENT), ("sub-item", CHILD)] {
        let dir = temp_dir(&format!("move held {name}"));
        let report = format!("Report uuid:{held}");
        let (mut app, work) = two_files(
            &dir,
            &format!("{}\n{}\n", todo[0], todo[1]),
            &format!("{report}\n"),
        );

        open_editor(&mut app, 0);
        app.move_item(&work);

        let form = app.editing.as_ref().expect("the dialog stays open");
        assert_eq!(
            form.error.as_deref(),
            Some(
                "work.txt already holds an item with the uuid of one of these items; \
                 nothing was moved."
            ),
            "{name}"
        );
        assert_eq!(file_lines(&dir), todo);
        assert_eq!(lines(&work), [report]);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn the_dialogs_edits_are_moved() {
    let dir = temp_dir("move edits");
    let (mut app, work) = two_files(&dir, "Alpha\nBravo\n", "Report\n");

    open_editor(&mut app, 1).line = "Bravo, renamed".to_owned();
    app.move_item(&work);

    assert_eq!(file_lines(&dir), ["Alpha"]);
    assert!(lines(&work)[1].ends_with("Bravo, renamed"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_invalid_field_refuses_the_move() {
    let dir = temp_dir("move invalid");
    let (mut app, work) = two_files(&dir, "Alpha\nBravo\n", "Report\n");

    open_editor(&mut app, 1).due = "someday".to_owned();
    app.move_item(&work);

    assert!(app.editing.as_ref().unwrap().error.is_some());
    assert_eq!(file_lines(&dir), ["Alpha", "Bravo"]);
    assert_eq!(lines(&work), ["Report"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_stale_item_refuses_the_move() {
    let dir = temp_dir("move stale");
    let (mut app, work) = two_files(&dir, "Alpha\nBravo\n", "Report\n");

    open_editor(&mut app, 1);
    // What a pull that changed the item sets.
    app.file_mut().unwrap().stale = true;
    app.move_item(&work);

    let error = app.editing.as_ref().unwrap().error.as_deref().unwrap();
    assert!(error.contains("A sync changed this item"), "{error}");
    assert_eq!(file_lines(&dir), ["Alpha", "Bravo"]);
    assert_eq!(lines(&work), ["Report"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_move_is_refused_when_a_pull_changed_a_sub_item_meanwhile() {
    let dir = temp_dir("move stale sub-item");
    let todo = format!("Plan the trip uuid:{PARENT}\nBook the hotel uuid:{CHILD} sub:{PARENT}\n");
    let (mut app, work) = two_files(&dir, &todo, "Report\n");
    open_editor(&mut app, 0);
    app.ask_move(MoveTarget {
        path: work.clone(),
        name: "work.txt".to_owned(),
    });
    assert_eq!(
        app.editing
            .as_ref()
            .unwrap()
            .confirm_move
            .as_ref()
            .unwrap()
            .sub_items,
        1
    );

    // What a pull that changed the sub-item does.
    let changed =
        format!("Plan the trip uuid:{PARENT}\nBook a cheaper hotel uuid:{CHILD} sub:{PARENT}\n");
    std::fs::write(dir.join("todo.txt"), &changed).unwrap();
    let source = app.file().unwrap().path.clone();
    app.reload(&[source]);
    app.move_item(&work);

    let error = app.editing.as_ref().unwrap().error.as_deref().unwrap();
    assert!(error.contains("A sync changed this item"), "{error}");
    assert_eq!(
        std::fs::read_to_string(dir.join("todo.txt")).unwrap(),
        changed
    );
    assert_eq!(lines(&work), ["Report"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_dialog_offers_the_other_loaded_files() {
    let dir = temp_dir("move targets");
    let (mut app, work) = two_files(&dir, "Alpha\n", "Report\n");
    app.files.push(OpenFile {
        error: Some("missing".to_owned()),
        ..OpenFile::new(dir.join("missing.txt"), None)
    });

    let form = open_editor(&mut app, 0);

    let targets: Vec<_> = form.targets.iter().map(|target| &target.path).collect();
    assert_eq!(targets, [&work]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_target_that_is_no_longer_loaded_is_named() {
    let dir = temp_dir("move gone");
    let (mut app, work) = two_files(&dir, "Alpha\n", "Report\n");
    open_editor(&mut app, 0);
    app.files.last_mut().unwrap().library = None;

    app.move_item(&work);

    let error = app.editing.as_ref().unwrap().error.as_deref().unwrap();
    assert!(error.contains("work.txt is no longer open"), "{error}");
    assert_eq!(file_lines(&dir), ["Alpha"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_move_whose_target_save_failed_waits_and_is_written_later() {
    let dir = temp_dir("move failed save");
    let (mut app, work) = two_files(&dir, "Alpha\nBravo\n", "Report\n");
    let original = read_only(&work);

    open_editor(&mut app, 1);
    app.move_item(&work);

    assert_eq!(file_lines(&dir), ["Alpha", "Bravo"]);
    assert_eq!(lines(&work), ["Report"]);
    assert!(app.files.iter().all(|file| file.pending.len() == 1));
    assert!(!app.can_close(app.file().unwrap()));

    std::fs::set_permissions(&work, original).unwrap();
    app.flush();

    assert_eq!(file_lines(&dir), ["Alpha"]);
    assert_eq!(lines(&work), ["Report", "Bravo"]);
    assert!(app.files.iter().all(|file| file.pending.is_empty()));
    let _ = std::fs::remove_dir_all(dir);
}

/// A three-level tree whose leaf precedes the middle item, so the middle item is not the first of
/// the items moved with it.
fn tree() -> String {
    format!(
        "Plan the trip uuid:{PARENT}\nPay the deposit sub:{CHILD}\nOther\n\
         Book the hotel uuid:{CHILD} sub:{PARENT}\n"
    )
}

#[test]
fn a_moved_sub_item_arrives_as_a_top_level_item() {
    for (name, renamed, arrived) in [
        ("as it was", None, "Book the hotel"),
        ("renamed", Some("Book a hotel"), "Book a hotel"),
    ] {
        let dir = temp_dir(&format!("move middle {name}"));
        let (mut app, work) = two_files(&dir, &tree(), "Report\n");

        let form = open_editor(&mut app, 3);
        if let Some(line) = renamed {
            form.line = line.to_owned();
        }
        app.move_item(&work);

        assert_eq!(
            file_lines(&dir),
            [format!("Plan the trip uuid:{PARENT}"), "Other".to_owned()],
            "{name}"
        );
        assert_eq!(
            lines(&work),
            [
                "Report".to_owned(),
                format!("Pay the deposit sub:{CHILD}"),
                format!("{arrived} uuid:{CHILD}"),
            ],
            "{name}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn a_moved_leaf_arrives_without_its_sub_tag() {
    let dir = temp_dir("move leaf");
    let (mut app, work) = two_files(&dir, &tree(), "Report\n");

    open_editor(&mut app, 1);
    app.move_item(&work);

    assert_eq!(
        file_lines(&dir),
        [
            format!("Plan the trip uuid:{PARENT}"),
            "Other".to_owned(),
            format!("Book the hotel uuid:{CHILD} sub:{PARENT}"),
        ]
    );
    assert_eq!(lines(&work), ["Report", "Pay the deposit"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_failed_move_keeps_the_item_under_its_parent() {
    let dir = temp_dir("move failed link");
    let (mut app, work) = two_files(&dir, &tree(), "Report\n");
    let original = read_only(&work);

    open_editor(&mut app, 3).line = "Book a hotel".to_owned();
    app.move_item(&work);
    // What a conflict in the target does: its half can no longer arrive.
    app.files.last_mut().unwrap().library = None;
    app.flush();

    assert_eq!(
        file_lines(&dir),
        [
            format!("Plan the trip uuid:{PARENT}"),
            format!("Pay the deposit sub:{CHILD}"),
            "Other".to_owned(),
            format!("Book a hotel uuid:{CHILD} sub:{PARENT}"),
        ]
    );
    let error = app.file().unwrap().error.as_deref().unwrap();
    assert!(error.contains("stays here"), "{error}");
    assert_eq!(lines(&work), ["Report"]);
    assert!(app.files.iter().all(|file| file.pending.is_empty()));

    std::fs::set_permissions(&work, original).unwrap();
    let _ = std::fs::remove_dir_all(dir);
}
