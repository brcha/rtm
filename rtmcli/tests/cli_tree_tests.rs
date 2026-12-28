use chrono::Local;
use rstest::rstest;
use rstest_reuse::{apply, template};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const U1: &str = "00000000-0000-0000-0000-000000000001";
const U2: &str = "00000000-0000-0000-0000-000000000002";
const U3: &str = "00000000-0000-0000-0000-000000000003";

/// A done sub-item with a uuid of its own, in place of the tree's last line.
const SWEEP: &str = "x 2026-12-01 Sweep uuid:00000000-0000-0000-0000-000000000003 \
    sub:00000000-0000-0000-0000-000000000001";

const OWN_TREE: &str = "an item cannot be moved under itself or an item below it";
const DONE_ITEM: &str = "the parent of a done item cannot be changed";

#[template]
#[rstest]
#[case::past_the_end("9")]
#[case::zero("0")]
#[case::unknown_uuid("00000000-0000-0000-0000-0000000000ff")]
#[case::text("Clean")]
fn each_unknown_id(#[case] id: &str) {}

/// A sub-item written before its parent, and an unrelated item inside the tree's lines, so that
/// tree order and file order differ at every row but the last.
fn tree() -> String {
    format!(
        "Empty the bag sub:{U2}\n\
         Clean the house uuid:{U1}\n\
         Buy milk\n\
         Vacuum uuid:{U2} sub:{U1}\n\
         Dust sub:{U1}\n\
         x 2026-12-01 Sweep sub:{U1}\n"
    )
}

fn todo_file(name: &str, content: &str) -> PathBuf {
    // Its own directory per call: the cases of one test run side by side.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("rtmcli-tree-{pid}-{call}-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("todo.txt");
    fs::write(&file, content).unwrap();
    file
}

fn cleanup(file: &Path) {
    fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

/// rtmcli on `file` with `args`, with the environment that would change the outcome cleared.
fn command(file: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rtmcli"));
    command
        .arg("-f")
        .arg(file)
        .args(args)
        .env_remove("RTM_NO_SYNC")
        .env_remove("RTM_VCS")
        .env_remove("RTM_UPDATE_URL")
        .env_remove("RTM_ARCHIVE_DAYS")
        .env_remove("TODOTXT");
    command
}

fn rtmcli(file: &Path, args: &[&str]) -> Output {
    command(file, args).output().unwrap()
}

/// `rtmcli` with `input` on its standard input.
fn rtmcli_with_input(file: &Path, args: &[&str], input: &str) -> Output {
    let mut child = command(file, args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

/// The lines a successful command prints after the header of `list`.
fn rows(output: &Output) -> Vec<String> {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout.clone())
        .unwrap()
        .lines()
        .skip(1)
        .map(str::to_owned)
        .collect()
}

fn today() -> String {
    Local::now().date_naive().format("%Y-%m-%d").to_string()
}

/// The exit code and stderr of a failed command.
fn failure(output: &Output) -> (Option<i32>, String) {
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn file_lines(file: &Path) -> Vec<String> {
    file_lines_of(&fs::read_to_string(file).unwrap())
}

fn file_lines_of(content: &str) -> Vec<String> {
    content.lines().map(str::to_owned).collect()
}

#[test]
fn list_prints_the_tree() {
    let file = todo_file("list", &tree());
    assert_eq!(
        rows(&rtmcli(&file, &["list"])),
        [
            format!("1. Clean the house uuid:{U1}"),
            format!("2.   Vacuum uuid:{U2} sub:{U1}"),
            format!("3.     Empty the bag sub:{U2}"),
            format!("4.   Dust sub:{U1}"),
            "5. Buy milk".to_owned(),
        ]
    );
    cleanup(&file);
}

#[test]
fn list_completed_puts_a_done_sub_item_at_the_top() {
    let file = todo_file("list-done", &tree());
    assert_eq!(
        rows(&rtmcli(&file, &["list", "-c"])),
        [format!("1. x 2026-12-01 Sweep sub:{U1}")]
    );
    cleanup(&file);
}

#[test]
fn list_hangs_an_item_under_its_nearest_listed_parent() {
    let today = today();
    let content = format!(
        "Order paint due:{today} sub:{U2}\n\
         Renovate due:{today} uuid:{U1}\n\
         Choose a colour uuid:{U2} sub:{U1}\n"
    );
    let file = todo_file("list-date", &content);
    assert_eq!(
        rows(&rtmcli(&file, &["list", "today"])),
        [
            format!("1. Renovate due:{today} uuid:{U1}"),
            format!("2.   Order paint due:{today} sub:{U2}"),
        ]
    );
    cleanup(&file);
}

#[test]
fn list_right_aligns_the_numbers_of_ten_rows() {
    let mut content = format!("Parent uuid:{U1}\n");
    for n in 1..=9 {
        content += &format!("Child {n} sub:{U1}\n");
    }
    let file = todo_file("list-ten", &content);
    let mut expected = vec![format!(" 1. Parent uuid:{U1}")];
    for n in 1..=9 {
        expected.push(format!("{:>2}.   Child {n} sub:{U1}", n + 1));
    }
    assert_eq!(rows(&rtmcli(&file, &["list"])), expected);
    cleanup(&file);
}

#[test]
fn complete_takes_the_number_list_prints() {
    let file = todo_file("complete", &tree());
    let before = file_lines(&file);
    let output = rtmcli(&file, &["complete", "3"]);
    assert!(output.status.success(), "{output:?}");
    let after = file_lines(&file);
    assert!(after[0].starts_with("x "), "{after:?}");
    assert!(after[0].contains("Empty the bag"), "{after:?}");
    assert_eq!(after[1..], before[1..]);
    cleanup(&file);
}

#[test]
fn complete_with_a_date_filter_takes_the_number_of_that_list() {
    let today = today();
    let content = format!(
        "Order paint due:{today} sub:{U2}\n\
         Renovate due:{today} uuid:{U1}\n\
         Choose a colour uuid:{U2} sub:{U1}\n"
    );
    let file = todo_file("complete-date", &content);
    let before = file_lines(&file);
    let output = rtmcli(&file, &["complete", "today", "2"]);
    assert!(output.status.success(), "{output:?}");
    let after = file_lines(&file);
    assert!(after[0].starts_with("x "), "{after:?}");
    assert!(after[0].contains("Order paint"), "{after:?}");
    assert_eq!(after[1..], before[1..]);
    cleanup(&file);
}

#[test]
fn complete_prints_the_items_it_completes_as_a_tree() {
    let fixture: Vec<&str> = include_str!("../../todotxt/tests/fixtures/item_tree.txt")
        .lines()
        .collect();
    let file = todo_file("complete-shared-tree", &fixture.join("\n"));
    let name = file.display();
    assert_eq!(
        rows(&rtmcli(&file, &["list"]))[1],
        format!(" 2.   {}", fixture[4])
    );
    let output = rtmcli(&file, &["complete", "2"]);
    assert!(output.status.success(), "{output:?}");
    let today = today();
    let done = |i: usize| format!("x {today} {}", fixture[i]);
    // The completed Measure the floor (line 8) is not printed: the count is 5, not the 6 that
    // delete takes.
    let mut expected = vec![format!("Completed 5 item(s) in '{name}':"), done(4)];
    for (depth, i) in [(1, 3), (1, 6), (2, 0), (2, 7)] {
        expected.push(format!("{}{}", "  ".repeat(depth), done(i)));
    }
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(stdout.lines().collect::<Vec<_>>(), expected);
    let after: Vec<String> = fixture
        .iter()
        .enumerate()
        .map(|(i, line)| {
            if [0, 3, 4, 6, 7].contains(&i) {
                done(i)
            } else {
                line.to_string()
            }
        })
        .collect();
    assert_eq!(file_lines(&file), after);
    cleanup(&file);
}

#[test]
fn delete_takes_the_number_list_prints() {
    let file = todo_file("delete", &tree());
    let mut expected = file_lines(&file);
    let dust = expected.remove(4);
    assert!(dust.starts_with("Dust"));
    let output = rtmcli(&file, &["delete", "4", "--yes"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(file_lines(&file), expected);
    cleanup(&file);
}

#[rstest]
#[case::with_yes(&["delete", "2", "--yes"], "", "")]
#[case::answered_y(&["delete", "2"], "y\n", "Delete? [y/N] ")]
fn delete_prints_the_items_it_takes_as_a_tree(
    #[case] args: &[&str],
    #[case] input: &str,
    #[case] prompt: &str,
) {
    let fixture: Vec<&str> = include_str!("../../todotxt/tests/fixtures/item_tree.txt")
        .lines()
        .collect();
    // Order the tiles, Remove the old floor, Replace the floor, Tile the floor, Rent a tile
    // cutter and the completed Measure the floor go; the list hides the completed one.
    let gone = [0, 3, 4, 6, 7, 8];
    let left: Vec<&str> = (0..fixture.len())
        .filter(|i| !gone.contains(i))
        .map(|i| fixture[i])
        .collect();
    let after = [
        (0, 1),
        (1, 5),
        (2, 10),
        (3, 11),
        (3, 14),
        (2, 13),
        (1, 15),
        (0, 2),
        (0, 9),
        (1, 12),
        (0, 16),
    ];
    let listed: Vec<String> = after
        .iter()
        .enumerate()
        .map(|(row, (depth, i))| format!("{:>2}. {}{}", row + 1, "  ".repeat(*depth), fixture[*i]))
        .collect();

    let file = todo_file("delete-shared-tree", &fixture.join("\n"));
    let name = file.display();
    assert_eq!(
        rows(&rtmcli(&file, &["list"]))[1],
        format!(" 2.   {}", fixture[4])
    );
    let output = rtmcli_with_input(&file, args, input);
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let mut expected = vec![format!("Deleting from '{name}':"), fixture[4].to_string()];
    for (depth, i) in [(1, 3), (1, 6), (2, 0), (2, 7), (1, 8)] {
        expected.push(format!("{}{}", "  ".repeat(depth), fixture[i]));
    }
    expected.push(format!("{prompt}Deleted 6 item(s) from '{name}'"));
    assert_eq!(stdout.lines().collect::<Vec<_>>(), expected);
    assert_eq!(file_lines(&file), left);
    assert_eq!(rows(&rtmcli(&file, &["list"])), listed);
    cleanup(&file);
}

/// The uuid a line carries.
fn uuid_of(line: &str) -> &str {
    line.split("uuid:")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
}

#[test]
fn add_parent_by_number_gives_the_parent_a_uuid_once() {
    let file = todo_file("add-number", "Clean the house\nBuy milk\n");
    let output = rtmcli(&file, &["add", "--parent", "2", "Vacuum"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("Added item to '{}'\n", file.display())
    );
    let after = file_lines(&file);
    assert_eq!(after.len(), 3);
    assert_eq!(after[0], "Clean the house");
    assert!(after[1].starts_with("Buy milk uuid:"), "{after:?}");
    let uuid = uuid_of(&after[1]);
    assert_eq!(after[2], format!("{} Vacuum sub:{uuid}", today()));

    let output = rtmcli(&file, &["add", "-p", "2", "Wipe"]);
    assert!(output.status.success(), "{output:?}");
    let again = file_lines(&file);
    assert_eq!(again[..3], after[..]);
    assert_eq!(again[3], format!("{} Wipe sub:{uuid}", today()));
    cleanup(&file);
}

#[test]
fn add_parent_by_a_number_inside_the_tree() {
    let file = todo_file("add-tree", &tree());
    let output = rtmcli(&file, &["add", "--parent", "3", "Buy new bags"]);
    assert!(output.status.success(), "{output:?}");
    let after = file_lines(&file);
    assert!(after[0].starts_with("Empty the bag sub:"), "{after:?}");
    let uuid = uuid_of(&after[0]);
    assert_eq!(after[6], format!("{} Buy new bags sub:{uuid}", today()));
    assert_eq!(after[1..6], file_lines_of(&tree())[1..]);
    cleanup(&file);
}

#[test]
fn add_parent_by_uuid() {
    let file = todo_file("add-uuid", &tree());
    let output = rtmcli(&file, &["add", "--parent", U1, "Mop"]);
    assert!(output.status.success(), "{output:?}");
    let after = file_lines(&file);
    assert_eq!(after[..6], file_lines_of(&tree())[..]);
    assert_eq!(after[6], format!("{} Mop sub:{U1}", today()));
    cleanup(&file);
}

#[test]
fn add_parent_refuses_a_done_parent() {
    let content = format!("x 2026-12-01 Paint the fence uuid:{U1}\nBuy milk\n");
    let file = todo_file("add-done", &content);
    let (code, stderr) = failure(&rtmcli(&file, &["add", "--parent", U1, "Sand it"]));
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(
        stderr,
        format!(
            "Error: a done item cannot get a sub-item: x 2026-12-01 Paint the fence uuid:{U1}\n\
             Nothing was changed.\n"
        )
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), content);
    cleanup(&file);
}

#[apply(each_unknown_id)]
fn add_parent_refuses_an_unknown_parent(id: &str) {
    let file = todo_file("add-unknown", &tree());
    let (code, stderr) = failure(&rtmcli(&file, &["add", "--parent", id, "Mop"]));
    assert_eq!(code, Some(1), "{id}: {stderr}");
    assert!(stderr.starts_with("Error: "), "{id}: {stderr}");
    assert_eq!(fs::read_to_string(&file).unwrap(), tree(), "{id}");
    cleanup(&file);
}

#[test]
fn add_parent_does_not_create_a_missing_file() {
    let file = todo_file("add-missing", "");
    fs::remove_file(&file).unwrap();
    let (code, stderr) = failure(&rtmcli(&file, &["add", "--parent", "1", "Mop"]));
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("Error loading file"), "{stderr}");
    assert!(!file.exists());
    cleanup(&file);
}

#[rstest]
#[case::uuid(format!("Mop uuid:{U1}"))]
#[case::sub(format!("Mop sub:{U1}"))]
fn add_parent_refuses_a_typed_link(#[case] line: String) {
    let file = todo_file("add-typed", &tree());
    let (code, stderr) = failure(&rtmcli(&file, &["add", "--parent", "1", &line]));
    assert_eq!(code, Some(1), "{line}: {stderr}");
    assert!(stderr.starts_with("Error: "), "{line}: {stderr}");
    assert_eq!(fs::read_to_string(&file).unwrap(), tree(), "{line}");
    cleanup(&file);
}

fn moved(file: &Path, lines: &[String]) -> String {
    format!(
        "Moved item in '{}':\n{}\n",
        file.display(),
        lines.join("\n")
    )
}

#[test]
fn move_under_a_parent_without_a_uuid_gives_it_one() {
    let file = todo_file("move-number", &tree());
    let output = rtmcli(&file, &["move", "2", "--parent", "5"]);
    assert!(output.status.success(), "{output:?}");
    let after = file_lines(&file);
    assert!(after[2].starts_with("Buy milk uuid:"), "{after:?}");
    let uuid = uuid_of(&after[2]);
    let mut expected = file_lines_of(&tree());
    expected[2] = format!("Buy milk uuid:{uuid}");
    expected[3] = format!("Vacuum uuid:{U2} sub:{uuid}");
    assert_eq!(after, expected);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        moved(
            &file,
            &[
                format!("Buy milk uuid:{uuid}"),
                format!("  Vacuum uuid:{U2} sub:{uuid}")
            ]
        )
    );
    assert_eq!(
        rows(&rtmcli(&file, &["list"])),
        [
            format!("1. Clean the house uuid:{U1}"),
            format!("2.   Dust sub:{U1}"),
            format!("3. Buy milk uuid:{uuid}"),
            format!("4.   Vacuum uuid:{U2} sub:{uuid}"),
            format!("5.     Empty the bag sub:{U2}"),
        ]
    );
    cleanup(&file);
}

#[test]
fn move_by_uuid_under_a_parent_that_has_one() {
    let file = todo_file("move-uuid", &tree());
    let output = rtmcli(&file, &["move", "5", "-p", U2]);
    assert!(output.status.success(), "{output:?}");
    let mut expected = file_lines_of(&tree());
    expected[2] = format!("Buy milk sub:{U2}");
    assert_eq!(file_lines(&file), expected);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        moved(
            &file,
            &[
                format!("Vacuum uuid:{U2} sub:{U1}"),
                format!("  Buy milk sub:{U2}")
            ]
        )
    );
    cleanup(&file);
}

#[test]
fn move_to_the_top_level_keeps_the_sub_items_with_the_item() {
    let file = todo_file("move-top", &tree());
    let output = rtmcli(&file, &["move", "2", "--top"]);
    assert!(output.status.success(), "{output:?}");
    let mut expected = file_lines_of(&tree());
    expected[3] = format!("Vacuum uuid:{U2}");
    assert_eq!(file_lines(&file), expected);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        moved(&file, &[format!("Vacuum uuid:{U2}")])
    );
    assert_eq!(
        rows(&rtmcli(&file, &["list"])),
        [
            format!("1. Clean the house uuid:{U1}"),
            format!("2.   Dust sub:{U1}"),
            "3. Buy milk".to_owned(),
            format!("4. Vacuum uuid:{U2}"),
            format!("5.   Empty the bag sub:{U2}"),
        ]
    );
    cleanup(&file);
}

#[rstest]
#[case::under_its_parent(&["move", "4", "--parent", "1"])]
#[case::at_the_top_level(&["move", "5", "--top"])]
fn move_to_where_the_item_is_writes_nothing(#[case] args: &[&str]) {
    let content = tree().replace('\n', "\r\n");
    let file = todo_file("move-there", &content);
    let output = rtmcli(&file, args);
    assert!(output.status.success(), "{args:?}: {output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "Nothing to move in '{}': the item is already there\n",
            file.display()
        ),
        "{args:?}"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), content, "{args:?}");
    cleanup(&file);
}

#[rstest]
#[case::under_itself(&["move", "2", "-p", "2"], format!("Vacuum uuid:{U2} sub:{U1}"), OWN_TREE)]
#[case::under_itself_by_uuid(
    &["move", "2", "-p", U2],
    format!("Vacuum uuid:{U2} sub:{U1}"),
    OWN_TREE
)]
#[case::under_its_sub_item(
    &["move", "1", "-p", "3"],
    format!("Clean the house uuid:{U1}"),
    OWN_TREE
)]
#[case::a_done_item_under_a_parent(&["move", U3, "-p", "5"], SWEEP.to_owned(), DONE_ITEM)]
#[case::a_done_item_to_the_top_level(&["move", U3, "--top"], SWEEP.to_owned(), DONE_ITEM)]
#[case::a_done_item_already_under_the_parent(
    &["move", U3, "-p", "1"],
    SWEEP.to_owned(),
    DONE_ITEM
)]
#[case::a_done_item_under_itself(&["move", U3, "-p", U3], SWEEP.to_owned(), DONE_ITEM)]
#[case::under_a_done_item(
    &["move", "5", "-p", U3],
    SWEEP.to_owned(),
    "a done item cannot get a sub-item"
)]
fn move_refuses_what_the_library_refuses(
    #[case] args: &[&str],
    #[case] line: String,
    #[case] reason: &str,
) {
    let content = tree().replace(&format!("x 2026-12-01 Sweep sub:{U1}"), SWEEP);
    let file = todo_file("move-refuse", &content);
    let (code, stderr) = failure(&rtmcli(&file, args));
    assert_eq!(code, Some(1), "{args:?}: {stderr}");
    assert_eq!(
        stderr,
        format!("Error: {reason}: {line}\nNothing was changed.\n"),
        "{args:?}"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), content, "{args:?}");
    cleanup(&file);
}

#[test]
fn move_tells_two_identical_lines_apart_only_when_asked_for_the_same_one() {
    let file = todo_file("move-twins", "Buy milk\nBuy milk\n");
    let (code, stderr) = failure(&rtmcli(&file, &["move", "2", "-p", "2"]));
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "Buy milk\nBuy milk\n");

    let output = rtmcli(&file, &["move", "2", "-p", "1"]);
    assert!(output.status.success(), "{output:?}");
    let after = file_lines(&file);
    let parent = after.iter().find(|l| l.contains("uuid:")).unwrap();
    let child = after.iter().find(|l| l.contains("sub:")).unwrap();
    assert_eq!(
        child,
        &format!("Buy milk sub:{}", uuid_of(parent)),
        "{after:?}"
    );
    cleanup(&file);
}

#[apply(each_unknown_id)]
fn move_refuses_an_unknown_id(
    id: &str,
    #[values(&["move", "ID", "--top"], &["move", "4", "-p", "ID"])] command: &[&str],
) {
    let file = todo_file("move-unknown", &tree());
    let args: Vec<&str> = command
        .iter()
        .map(|&arg| if arg == "ID" { id } else { arg })
        .collect();
    let (code, stderr) = failure(&rtmcli(&file, &args));
    assert_eq!(code, Some(1), "{args:?}: {stderr}");
    assert!(stderr.starts_with("Error: "), "{args:?}: {stderr}");
    assert_eq!(fs::read_to_string(&file).unwrap(), tree(), "{args:?}");
    cleanup(&file);
}

#[rstest]
#[case::neither(&["move", "4"])]
#[case::both(&["move", "4", "--parent", "1", "--top"])]
fn move_needs_exactly_one_of_parent_and_top(#[case] args: &[&str]) {
    let file = todo_file("move-usage", &tree());
    let (code, stderr) = failure(&rtmcli(&file, args));
    assert_eq!(code, Some(2), "{args:?}: {stderr}");
    assert_eq!(fs::read_to_string(&file).unwrap(), tree(), "{args:?}");
    cleanup(&file);
}
