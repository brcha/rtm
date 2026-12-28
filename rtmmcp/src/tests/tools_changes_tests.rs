use super::support_tests::*;
use super::*;
use crate::fixtures::{SUB, UUID, each_link_tag};
use rstest::rstest;
use rstest_reuse::apply;

#[test]
fn test_add_stamps_the_creation_date_and_returns_the_number() {
    let source = source_with("Buy milk\n");
    let today = Local::now().date_naive();
    let result = add_item(&source, "(B) Call the bank +money").unwrap();
    assert_eq!(result, format!("Added 2 (B) {today} Call the bank +money"));
    assert_eq!(
        lines(&source)[1],
        format!("(B) {today} Call the bank +money")
    );
    remove(source);
}

#[test]
fn test_add_refuses_an_invalid_line() {
    let source = source_with("Buy milk\n");
    assert!(add_item(&source, "   ").is_err());
    assert!(add_item(&source, "Pay rent\nCall Mom").is_err());
    assert!(add_item(&source, "Pay rent\rCall Mom").is_err());
    assert_eq!(lines(&source), ["Buy milk"]);
    remove(source);
}

#[test]
fn test_add_refuses_a_threshold_after_the_due_date() {
    let source = source_with("Buy milk\n");
    let error = add_item(&source, "Pay rent due:2026-01-05 t:2026-01-10").unwrap_err();
    assert_eq!(
        error,
        "'Pay rent due:2026-01-05 t:2026-01-10' cannot be saved: \
         threshold date 2026-01-10 is after due date 2026-01-05."
    );
    assert_eq!(lines(&source), ["Buy milk"]);
    remove(source);
}

#[test]
fn test_edit_refuses_a_threshold_after_the_due_date() {
    let source = source_with("Pay rent due:2026-01-05\n");
    let error = edit_item(
        &source,
        1,
        "Pay rent due:2026-01-05",
        "Pay rent due:2026-01-05 t:2026-01-10",
    )
    .unwrap_err();
    assert!(
        error.contains("threshold date 2026-01-10 is after due date 2026-01-05"),
        "{error}"
    );
    assert_eq!(lines(&source), ["Pay rent due:2026-01-05"]);
    remove(source);
}

#[test]
fn test_add_creates_a_missing_file() {
    let source = source_with("");
    std::fs::remove_file(&source.path).unwrap();
    add_item(&source, "2026-01-01 Buy milk").unwrap();
    assert_eq!(lines(&source), ["2026-01-01 Buy milk"]);
    remove(source);
}

#[test]
fn test_complete_and_uncomplete() {
    let source = source_with("2026-01-01 Buy milk\n");
    let today = Local::now().date_naive();
    let result = complete_item(&source, 1, "2026-01-01 Buy milk").unwrap();
    assert_eq!(result, format!("Completed 1 x {today} 2026-01-01 Buy milk"));
    let error = complete_item(&source, 1, &format!("x {today} 2026-01-01 Buy milk")).unwrap_err();
    assert!(error.contains("already completed"), "{error}");
    uncomplete_item(&source, 1, &format!("x {today} 2026-01-01 Buy milk")).unwrap();
    assert_eq!(lines(&source), ["2026-01-01 Buy milk"]);
    remove(source);
}

#[test]
fn test_completing_a_recurring_item_reports_the_next_one() {
    let source = source_with("2026-01-01 Water plants due:2026-01-05 rec:1w\n");
    // The line as listed, which is how a client names the item.
    let listed = list_items(&source, &Filter::default()).unwrap();
    let line = listed.strip_prefix("1 ").unwrap();
    let result = complete_item(&source, 1, line).unwrap();
    assert!(result.contains("\nNext: 2 "), "{result}");
    assert!(lines(&source)[1].contains("rec:"), "{:?}", lines(&source));
    remove(source);
}

#[test]
fn test_completing_a_recurring_item_with_sub_items_does_not_report_a_copy_as_the_next_one() {
    let parent = "00000000-0000-0000-0000-000000000001";
    let original = [
        format!("2026-01-01 Clean the house rec:1w uuid:{parent}"),
        format!("2026-01-01 Vacuum sub:{parent}"),
        format!("2026-01-01 Dust sub:{parent}"),
    ];
    let source = source_with(&format!("{}\n", original.join("\n")));
    let today = Local::now().date_naive();
    let result = complete_item(&source, 1, &original[0]).unwrap();
    let saved = lines(&source);
    let [completed, vacuum, dust, next, vacuum_copy, dust_copy] = saved.as_slice() else {
        panic!("three added lines: {saved:?}");
    };
    assert_eq!(
        result,
        format!(
            "Completed 3 items (the item and its open sub-items):\n\
             1 {completed}\n2 {vacuum}\n3 {dust}\nNext: 4 {next}"
        )
    );
    assert_eq!(completed, &format!("x {today} {}", original[0]));
    for (sub, line) in [vacuum, dust].into_iter().zip(&original[1..]) {
        assert_eq!(sub, &format!("x {today} {line}"));
    }
    let uuid = next.parse::<TodoItem>().unwrap().uuid.unwrap();
    assert_ne!(uuid.to_string(), parent);
    assert_eq!(vacuum_copy, &format!("{today} Vacuum sub:{uuid}"));
    assert_eq!(dust_copy, &format!("{today} Dust sub:{uuid}"));
    remove(source);
}

#[test]
fn test_completing_a_parent_lists_every_item_completed() {
    let parent = "00000000-0000-0000-0000-000000000001";
    let original = [
        format!("House uuid:{parent}"),
        format!("Kitchen sub:{parent}"),
        format!("x 2026-01-05 Garden sub:{parent}"),
        format!("Porch sub:{parent}"),
    ];
    let source = source_with(&format!("{}\n", original.join("\n")));
    let today = Local::now().date_naive();
    let result = complete_item(&source, 1, &original[0]).unwrap();
    assert_eq!(
        result,
        format!(
            "Completed 3 items (the item and its open sub-items):\n\
             1 x {today} {}\n2 x {today} {}\n4 x {today} {}",
            original[0], original[1], original[3]
        )
    );
    remove(source);
}

#[test]
fn test_completing_recurring_sub_items_reports_each_next_occurrence() {
    let parent = "00000000-0000-0000-0000-000000000001";
    let original = [
        format!("House uuid:{parent}"),
        format!("Water rec:1d sub:{parent}"),
        format!("Mop rec:1w sub:{parent}"),
    ];
    let source = source_with(&format!("{}\n", original.join("\n")));
    let result = complete_item(&source, 1, &original[0]).unwrap();
    let saved = lines(&source);
    let [house, water, mop, next_water, next_mop] = saved.as_slice() else {
        panic!("two added lines: {saved:?}");
    };
    assert_eq!(
        result,
        format!(
            "Completed 3 items (the item and its open sub-items):\n\
             1 {house}\n2 {water}\n3 {mop}\nNext: 4 {next_water}\nNext: 5 {next_mop}"
        )
    );
    remove(source);
}

#[test]
fn test_reopening_a_sub_item_lists_the_parents_reopened_with_it() {
    let parent = "00000000-0000-0000-0000-000000000001";
    let original = [
        format!("x 2026-01-05 House uuid:{parent}"),
        format!("x 2026-01-05 Kitchen sub:{parent}"),
    ];
    let source = source_with(&format!("{}\n", original.join("\n")));
    let result = uncomplete_item(&source, 2, &original[1]).unwrap();
    assert_eq!(
        result,
        format!(
            "Reopened 2 items (the item and the completed items above it):\n\
             2 Kitchen sub:{parent}\n1 House uuid:{parent}"
        )
    );
    remove(source);
}

#[test]
fn test_a_moved_item_is_found_by_its_line() {
    // The file changed since the client listed it: "Pay rent" was 2, now 3.
    let source = source_with("Buy milk\nCall mom\nPay rent\n");
    complete_item(&source, 2, "Pay rent").unwrap();
    assert!(lines(&source)[2].starts_with("x "));
    assert_eq!(lines(&source)[1], "Call mom");
    remove(source);
}

#[test]
fn test_a_changed_item_is_not_touched() {
    let source = source_with("Buy oat milk\n");
    let error = delete_item(&source, 1, "Buy milk").unwrap_err();
    assert!(error.contains("list the items again"), "{error}");
    assert!(error.ends_with("Nothing was changed."), "{error}");
    assert_eq!(lines(&source), ["Buy oat milk"]);
    remove(source);
}

#[test]
fn test_a_changed_item_with_a_uuid_shows_its_new_line() {
    let uuid = "uuid:6f3c8f0e-2b1a-4c5d-9e8f-7a6b5c4d3e2f";
    let source = source_with(&format!("Buy oat milk {uuid}\n"));
    let error = edit_item(&source, 1, &format!("Buy milk {uuid}"), "Buy soy milk").unwrap_err();
    assert!(
        error.contains(&format!("It now reads: 1 Buy oat milk {uuid}")),
        "{error}"
    );
    remove(source);
}

#[test]
fn test_edit_keeps_the_creation_date_and_links() {
    let uuid = "uuid:6f3c8f0e-2b1a-4c5d-9e8f-7a6b5c4d3e2f";
    let source = source_with(&format!("2026-01-01 Buy milk {uuid}\nOther\n"));
    edit_item(
        &source,
        1,
        &format!("2026-01-01 Buy milk {uuid}"),
        "(A) Buy oat milk due:2026-02-01",
    )
    .unwrap();
    assert_eq!(
        lines(&source),
        [
            format!("(A) 2026-01-01 Buy oat milk due:2026-02-01 {uuid}"),
            "Other".to_owned()
        ]
    );
    remove(source);
}

#[test]
fn test_delete_removes_sub_items_and_lists_them() {
    let parent = "uuid:6f3c8f0e-2b1a-4c5d-9e8f-7a6b5c4d3e2f";
    let source = source_with(&format!(
        "Plan trip {parent}\nBook hotel sub:6f3c8f0e-2b1a-4c5d-9e8f-7a6b5c4d3e2f\nBuy milk\n"
    ));
    let result = delete_item(&source, 1, &format!("Plan trip {parent}")).unwrap();
    assert!(result.starts_with("Deleted 2 items"), "{result}");
    assert!(result.contains("Book hotel"), "{result}");
    assert_eq!(lines(&source), ["Buy milk"]);
    remove(source);
}

#[test]
fn test_delete_lists_the_removed_items_as_a_tree() {
    let text = include_str!("../../../todotxt/tests/fixtures/item_tree.txt");
    let fixture: Vec<&str> = text.lines().collect();
    let source = source_with(text);
    let result = delete_item(&source, 5, fixture[4]).unwrap();
    // (depth, fixture index): a sub-item under its parent, though the file holds it before.
    let tree = [(0, 4), (1, 3), (1, 6), (2, 0), (2, 7), (1, 8)];
    let listed: Vec<String> = tree
        .iter()
        .map(|&(depth, i)| format!("{}{}", "  ".repeat(depth), fixture[i]))
        .collect();
    assert_eq!(
        result,
        format!(
            "Deleted 6 items (the item and its sub-items):\n{}",
            listed.join("\n")
        )
    );
    let gone = [0, 3, 4, 6, 7, 8];
    let left: Vec<&str> = (0..fixture.len())
        .filter(|i| !gone.contains(i))
        .map(|i| fixture[i])
        .collect();
    assert_eq!(lines(&source), left);
    remove(source);
}

#[test]
fn test_writes_at_once_all_land() {
    let source = source_with("");
    let writers: Vec<_> = (0..8)
        .map(|n| {
            let source = source.clone();
            std::thread::spawn(move || add_item(&source, &format!("2026-01-01 Item {n}")).unwrap())
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    let mut found = lines(&source);
    found.sort();
    assert_eq!(
        found,
        (0..8)
            .map(|n| format!("2026-01-01 Item {n}"))
            .collect::<Vec<_>>()
    );
    remove(source);
}

#[test]
fn test_a_change_of_a_synced_file_is_committed() {
    let source = synced_source();
    add_item(&source, "2026-01-01 Pay rent").unwrap();
    let dir = source.path.parent().unwrap();
    assert_eq!(
        git(dir, &["log", "-1", "--format=%s"]),
        "rtm: add 2026-01-01 Pay rent"
    );
    assert_eq!(git(dir, &["status", "--porcelain", "todo.txt"]), "");
    remove(source);
}

#[test]
fn test_outside_changes_refuse_a_change_and_leave_the_file() {
    let source = synced_source();
    std::fs::write(&source.path, "Buy milk\nEdited by hand\n").unwrap();
    let error = add_item(&source, "2026-01-01 Pay rent").unwrap_err();
    assert!(error.contains("not committed by rtm"), "{error}");
    assert!(error.ends_with("Nothing was changed."), "{error}");
    assert_eq!(lines(&source), ["Buy milk", "Edited by hand"]);
    remove(source);
}

#[test]
fn test_a_write_waits_for_the_repository_lock() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    // Two files of one repository; detection reads markers, so an empty .git is enough.
    let source = source_with("Buy milk\n");
    let dir = source.path.parent().unwrap().to_owned();
    std::fs::create_dir(dir.join(".git")).unwrap();
    let work = Source {
        path: dir.join("work.txt"),
        ..source.clone()
    };
    std::fs::write(&work.path, "Write report\n").unwrap();

    // Another process writing todo.txt holds the repository's lock.
    let held = WriteLock::acquire(&rtmsync::lock_target(&source.path)).unwrap();
    let released = Arc::new(AtomicBool::new(false));
    let writer = {
        let (work, released) = (work.clone(), released.clone());
        std::thread::spawn(move || {
            add_item(&work, "2026-01-01 Send report").unwrap();
            released.load(Ordering::SeqCst)
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(200));
    released.store(true, Ordering::SeqCst);
    drop(held);
    assert!(
        writer.join().unwrap(),
        "work.txt was written while its repository was locked"
    );
    assert_eq!(lines(&work), ["Write report", "2026-01-01 Send report"]);
    remove(source);
}

#[test]
fn test_files_outside_any_repository_do_not_wait_for_each_other() {
    let home = source_with("Buy milk\n");
    let work = source_with("Write report\n");
    // Another process writing home.txt holds its lock; work.txt has a lock of its own.
    let _held = WriteLock::acquire(&rtmsync::lock_target(&home.path)).unwrap();
    let (done, finished) = std::sync::mpsc::channel();
    {
        let work = work.clone();
        std::thread::spawn(move || {
            done.send(add_item(&work, "2026-01-01 Send report"))
                .unwrap();
        });
    }
    // A timeout, not a hang, if the write ever waits for the other file's lock.
    let result = finished
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the write waited for another file's lock");
    result.unwrap();
    assert_eq!(lines(&work), ["Write report", "2026-01-01 Send report"]);
    remove(home);
    remove(work);
}

#[cfg(unix)]
#[test]
fn test_adding_to_a_symlinked_file_is_refused_and_changes_nothing() {
    let (source, refusal) = symlinked_source_with("Buy milk\n");
    assert_eq!(
        add_item(&source, "Call mom").unwrap_err(),
        format!("{refusal} Nothing was changed.")
    );
    assert_eq!(
        std::fs::read_to_string(source.path.with_file_name("real.txt")).unwrap(),
        "Buy milk\n"
    );
    remove(source);
}

/// The item `SUB` names.
const PARENT: &str = "Parent uuid:1a2b3c4d-5e6f-4a1b-8c2d-3e4f5a6b7c8d";

#[apply(each_link_tag)]
fn test_add_refuses_a_typed_link_tag(tag: &str) {
    let source = source_with("Buy milk\n");
    let line = format!("Buy bread {tag}");
    let error = add_item(&source, &line).unwrap_err();
    assert_eq!(
        error,
        format!(
            "'{line}' cannot be saved: \
             uuid: and sub: tags are set by linking items and cannot be typed."
        )
    );
    assert_eq!(lines(&source), ["Buy milk"]);
    remove(source);
}

#[test]
fn test_edit_accepts_the_items_own_link_tags() {
    let source = source_with(&format!("2026-01-01 Buy milk {UUID} {SUB}\n{PARENT}\n"));
    edit_item(
        &source,
        1,
        &format!("2026-01-01 Buy milk {UUID} {SUB}"),
        &format!("Buy oat milk {UUID} {SUB}"),
    )
    .unwrap();
    assert_eq!(
        lines(&source),
        [
            format!("2026-01-01 Buy oat milk {UUID} {SUB}"),
            PARENT.to_owned()
        ]
    );
    remove(source);
}

#[rstest]
#[case::another_uuid_on_a_linked_item(1, "uuid:00000000-0000-0000-0000-000000000009")]
#[case::another_sub_on_a_linked_item(1, "sub:00000000-0000-0000-0000-000000000009")]
#[case::a_uuid_on_an_item_without_one(2, UUID)]
#[case::a_sub_on_an_item_without_one(2, SUB)]
fn test_edit_refuses_a_changed_link_tag(#[case] number: usize, #[case] tag: &str) {
    let linked = format!("Buy milk {UUID} {SUB}");
    let before = [linked.as_str(), "Call mom", PARENT];
    let source = source_with(&format!("{}\n", before.join("\n")));
    let old = before[number - 1];
    let error = edit_item(&source, number, old, &format!("Changed {tag}")).unwrap_err();
    assert!(error.contains("cannot be typed"), "{tag}: {error}");
    assert!(error.ends_with("Nothing was changed."), "{error}");
    assert_eq!(lines(&source), before);
    remove(source);
}

#[test]
fn test_commit_subjects_leave_link_tags_out() {
    let linked = format!("2026-01-01 Buy milk {UUID} {SUB}");
    let source = synced_source_with(&format!("{linked}\n{PARENT}\n"));
    let dir = source.path.parent().unwrap().to_owned();
    let subject = || git(&dir, &["log", "-1", "--format=%s"]);
    let today = Local::now().date_naive();

    complete_item(&source, 1, &linked).unwrap();
    assert_eq!(subject(), "rtm: complete 2026-01-01 Buy milk");
    let done = lines(&source)[0].clone();
    uncomplete_item(&source, 1, &done).unwrap();
    assert_eq!(
        subject(),
        format!("rtm: uncomplete x {today} 2026-01-01 Buy milk")
    );
    edit_item(&source, 1, &linked, "Buy oat milk").unwrap();
    assert_eq!(subject(), "rtm: edit 2026-01-01 Buy milk");
    let edited = lines(&source)[0].clone();
    delete_item(&source, 1, &edited).unwrap();
    assert_eq!(subject(), "rtm: delete 2026-01-01 Buy oat milk");
    remove(source);
}

const FLAT: &str = "2026-11-03 Clean the flat";

#[test]
fn test_a_sub_item_gives_its_parent_a_uuid_and_shows_both_lines() {
    let source = source_with(&format!("{FLAT}\nBuy milk\n"));
    let today = Local::now().date_naive();
    let result = add_sub_item(&source, 1, FLAT, "Vacuum").unwrap();
    let saved = lines(&source);
    let uuid = uuid_of(&saved[0]);
    assert_eq!(saved[0], format!("{FLAT} uuid:{uuid}"));
    assert_eq!(saved[2], format!("{today} Vacuum sub:{uuid}"));
    assert_eq!(
        result,
        format!("Added 3 {}\nParent: 1 {}", saved[2], saved[0])
    );
    remove(source);
}

#[test]
fn test_a_sub_item_keeps_the_line_of_a_parent_that_has_a_uuid() {
    let parent = format!("{FLAT} {UUID}");
    let source = source_with(&format!("{parent}\n"));
    let result = add_sub_item(&source, 1, &parent, "Vacuum").unwrap();
    assert_eq!(lines(&source)[0], parent);
    assert!(
        result.ends_with(&format!("\nParent: 1 {parent}")),
        "{result}"
    );
    assert!(lines(&source)[1].ends_with(&format!("Vacuum sub:{}", &UUID[5..])));
    remove(source);
}

#[test]
fn test_a_second_sub_item_needs_the_parents_current_line() {
    let source = source_with(&format!("{FLAT}\n"));
    add_sub_item(&source, 1, FLAT, "Vacuum").unwrap();
    let current = lines(&source)[0].clone();
    let before = lines(&source);
    let error = add_sub_item(&source, 1, FLAT, "Mop the floor").unwrap_err();
    assert_eq!(
        error,
        format!(
            "No item reads '{FLAT}' any more; list the items again. \
             It now reads: 1 {current} Nothing was changed."
        )
    );
    assert_eq!(lines(&source), before);
    add_sub_item(&source, 1, &current, "Mop the floor").unwrap();
    let saved = lines(&source);
    assert_eq!(saved.len(), 3);
    assert_eq!(uuid_of(&saved[0]), uuid_of(&current));
    assert!(
        saved[2].ends_with(&format!("sub:{}", uuid_of(&current))),
        "{saved:?}"
    );
    remove(source);
}

#[rstest]
#[case::the_parents_number(1)]
#[case::a_number_past_the_end(5)]
fn test_an_identical_line_elsewhere_is_not_taken_for_the_parent(#[case] number: usize) {
    let source = source_with(&format!("{FLAT}\n{FLAT}\n"));
    add_sub_item(&source, 1, FLAT, "Vacuum").unwrap();
    let saved = lines(&source);
    let current = format!("It now reads: 1 {} Nothing was changed.", saved[0]);
    let error = add_sub_item(&source, number, FLAT, "Mop the floor").unwrap_err();
    assert!(
        error.contains(&format!("Item {number} no longer reads")),
        "{error}"
    );
    assert!(error.ends_with(&current), "{error}");
    assert_eq!(lines(&source), saved);
    remove(source);
}

#[test]
fn test_a_line_that_several_items_gained_a_uuid_on_has_no_hint() {
    let [a, b] = [
        "uuid:00000000-0000-0000-0000-00000000000a",
        "uuid:00000000-0000-0000-0000-00000000000b",
    ];
    let source = source_with(&format!("{FLAT} {a}\n{FLAT} {b}\n"));
    let error = add_sub_item(&source, 7, FLAT, "Vacuum").unwrap_err();
    assert_eq!(
        error,
        format!("No item reads '{FLAT}' any more; list the items again. Nothing was changed.")
    );
    // The number names one of them: that one is shown.
    let error = add_sub_item(&source, 2, FLAT, "Vacuum").unwrap_err();
    assert!(
        error.contains(&format!("It now reads: 2 {FLAT} {b}")),
        "{error}"
    );
    remove(source);
}

#[test]
fn test_editing_or_completing_a_parent_shows_its_new_line_once() {
    let source = source_with(&format!("{FLAT}\n"));
    add_sub_item(&source, 1, FLAT, "Vacuum").unwrap();
    let current = lines(&source)[0].clone();
    for error in [
        edit_item(&source, 1, FLAT, "Clean the house").unwrap_err(),
        complete_item(&source, 1, FLAT).unwrap_err(),
    ] {
        assert_eq!(error.matches("It now reads").count(), 1, "{error}");
        assert!(
            error.contains(&format!("It now reads: 1 {current}")),
            "{error}"
        );
    }
    remove(source);
}

const DONE: &str = "x 2026-01-05 Clean the flat";

#[rstest]
#[case::done(
    DONE,
    "Item 1 cannot be the parent: a done item cannot get a sub-item. Nothing was changed."
)]
#[case::vanished(
    "Sweep up",
    "No item reads 'Sweep up' any more; list the items again. Nothing was changed."
)]
fn test_a_sub_item_is_refused_for_a_done_or_vanished_parent(
    #[case] parent: &str,
    #[case] expected: &str,
) {
    let source = source_with(&format!("{DONE}\nBuy milk\n"));
    let error = add_sub_item(&source, 1, parent, "Vacuum").unwrap_err();
    assert_eq!(error, expected);
    assert_eq!(lines(&source), [DONE, "Buy milk"]);
    remove(source);
}

#[apply(each_link_tag)]
fn test_a_sub_item_is_refused_for_a_typed_tag(tag: &str) {
    let source = source_with(&format!("{DONE}\nBuy milk\n"));
    let line = format!("Vacuum {tag}");
    let error = add_sub_item(&source, 2, "Buy milk", &line).unwrap_err();
    assert!(error.contains("cannot be typed"), "{error}");
    assert_eq!(lines(&source), [DONE, "Buy milk"]);
    remove(source);
}

#[test]
fn test_a_sub_item_does_not_create_a_missing_file() {
    let source = source_with("");
    std::fs::remove_file(&source.path).unwrap();
    assert!(add_sub_item(&source, 1, FLAT, "Vacuum").is_err());
    assert!(!source.path.exists());
    remove(source);
}

#[test]
fn test_the_commit_subject_of_a_sub_item_leaves_link_tags_out() {
    let source = synced_source_with(&format!("{FLAT}\n"));
    let dir = source.path.parent().unwrap().to_owned();
    add_sub_item(&source, 1, FLAT, "Vacuum").unwrap();
    assert_eq!(git(&dir, &["log", "-1", "--format=%s"]), "rtm: add Vacuum");
    assert_eq!(git(&dir, &["status", "--porcelain", "todo.txt"]), "");
    remove(source);
}
