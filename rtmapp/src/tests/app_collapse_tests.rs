use super::support_tests::*;
use super::*;

const A: &str = "00000000-0000-0000-0000-00000000000a";
const B: &str = "00000000-0000-0000-0000-00000000000b";

fn uuid(text: &str) -> Uuid {
    Uuid::parse_str(text).unwrap()
}

fn contents() -> String {
    format!(
        "Root uuid:{A}\nChild uuid:{B} sub:{A}\nLeaf sub:{B}\nPlain\n\
         x 2026-01-02 2026-01-01 Done uuid:11111111-1111-4111-8111-111111111111\n"
    )
}

fn collapsed(app: &App) -> Vec<Uuid> {
    let mut found: Vec<_> = app.file().unwrap().collapsed.iter().copied().collect();
    found.sort();
    found
}

#[test]
fn toggling_adds_and_removes_the_uuid() {
    let dir = temp_dir("collapse toggle");
    let mut app = app_with(&dir, &contents());

    app.toggle_collapsed(1);
    assert_eq!(collapsed(&app), [uuid(B)]);
    app.toggle_collapsed(0);
    assert_eq!(collapsed(&app), [uuid(A), uuid(B)]);
    app.toggle_collapsed(1);
    assert_eq!(collapsed(&app), [uuid(A)]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_item_without_a_uuid_and_an_index_out_of_bounds_change_nothing() {
    let dir = temp_dir("collapse nothing");
    let mut app = app_with(&dir, &contents());

    app.toggle_collapsed(3);
    app.toggle_collapsed(99);
    assert!(collapsed(&app).is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_reload_that_renumbers_the_list_keeps_the_same_item_collapsed() {
    let dir = temp_dir("collapse reload");
    let mut app = app_with(&dir, &contents());
    app.toggle_collapsed(0);

    let file = dir.join("todo.txt");
    std::fs::write(&file, format!("New first line\n{}", contents())).unwrap();
    app.reload(&[resolve(&file).unwrap()]);

    let library = app.library().unwrap();
    assert_eq!(library.items[1].description, "Root");
    assert_eq!(collapsed(&app), [uuid(A)]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn adding_a_sub_item_expands_the_item_and_leaves_the_others_collapsed() {
    let dir = temp_dir("collapse add sub");
    let mut app = app_with(&dir, &contents());
    app.toggle_collapsed(0);
    app.toggle_collapsed(1);

    app.start_sub_items(0);
    assert!(app.sub_item_mode.is_some());
    assert_eq!(collapsed(&app), [uuid(B)]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_done_item_starts_no_mode_and_stays_collapsed() {
    let dir = temp_dir("collapse add done");
    let mut app = app_with(&dir, &contents());
    app.toggle_collapsed(4);

    app.start_sub_items(4);
    assert!(app.sub_item_mode.is_none());
    assert_eq!(collapsed(&app).len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn each_open_file_keeps_its_own_collapsed_items() {
    let dir = temp_dir("collapse two files");
    let write = |name: &str| {
        std::fs::write(dir.join(name), contents()).unwrap();
        resolve(&dir.join(name)).unwrap()
    };
    let (todo, work) = (write("todo.txt"), write("work.txt"));
    let mut config = AppConfig::default();
    config.add_file(&todo.to_string_lossy());
    config.add_file(&work.to_string_lossy());
    config.set_active(&todo.to_string_lossy());
    config.sync = false;
    let mut app = bare_app(&dir, None);
    (app.files, app.active) = open_session(&mut config);
    app.config = config;

    app.toggle_collapsed(0);
    app.switch(&work);
    assert!(collapsed(&app).is_empty());
    app.toggle_collapsed(1);
    assert_eq!(collapsed(&app), [uuid(B)]);
    app.switch(&todo);
    assert_eq!(collapsed(&app), [uuid(A)]);
    let _ = std::fs::remove_dir_all(dir);
}
