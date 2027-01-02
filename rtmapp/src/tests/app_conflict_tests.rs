//! A file closed by a conflict: its discard button, the question and what a discard leaves.

use super::support_tests::*;
use super::*;
use crate::fixtures::{each_interface, each_way_to_close};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rstest::rstest;
use rstest_reuse::apply;
use rtmsync::Vcs;

const BUTTON: &str = "Discard local changes…";
const QUESTION: &str = "Discard the local changes?";

/// The app on `a/todo.txt`, closed by the conflict of its change with one `b` pushed.
fn conflicted(dir: &Path, mobile: bool) -> Harness<'static, App> {
    let mut harness = synced_harness(dir);
    settle(&mut harness);
    harness.state_mut().mobile = mobile;
    push_from_b(dir, "Alpha from b\n");
    open_editor(harness.state_mut(), 0).line = "Alpha from a".to_owned();
    harness.state_mut().save_edit();
    settle(&mut harness);
    harness.state_mut().sync_now(Instant::now());
    settle(&mut harness);
    harness
}

fn click(harness: &mut Harness<'_, App>, button: &str) {
    harness.get_by_role_and_label(Role::Button, button).click();
    harness.run();
}

fn discard(harness: &mut Harness<'_, App>) {
    click(harness, BUTTON);
    click(harness, "Discard");
    wait_until(harness, |app| app.discarding.is_none());
    settle(harness);
}

fn line<'h>(harness: &'h Harness<'_, App>) -> &'h str {
    harness.state().file().unwrap().error.as_deref().unwrap()
}

fn rebase_stopped(clone: &Path) -> bool {
    let git_dir = clone.join(".git");
    git_dir.join("rebase-merge").exists() || git_dir.join("rebase-apply").exists()
}

fn head(repo: &Path) -> String {
    git(repo, &["rev-parse", "HEAD"])
}

#[apply(each_interface)]
fn a_file_closed_by_a_conflict_offers_the_discard(mobile: bool) {
    let dir = remote_and_clones("ui-conflict-button", "Alpha\n");
    let harness = conflicted(&dir, mobile);

    harness.get_by_label(line(&harness));
    harness.get_by_role_and_label(Role::Button, BUTTON);
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_interface)]
fn the_line_names_the_file_by_its_repository_on_a_phone(mobile: bool) {
    let dir = remote_and_clones("ui-conflict-name", "Alpha\n");
    let harness = conflicted(&dir, mobile);

    let path = &harness.state().file().unwrap().path;
    let repo = path.parent().unwrap().file_name().unwrap();
    let named = format!("{}:todo.txt", repo.to_str().unwrap());
    assert_eq!(line(&harness).contains(&named), mobile);
    assert_eq!(
        line(&harness).contains(&path.display().to_string()),
        !mobile
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_way_to_close)]
fn closing_the_question_changes_nothing(escape: bool) {
    let dir = remote_and_clones("ui-conflict-cancel", "Alpha\n");
    let mut harness = conflicted(&dir, false);
    let before = line(&harness).to_owned();

    click(&mut harness, BUTTON);
    harness.get_by_label(QUESTION);
    harness.get_by_label_contains("Every change in a that was not synced is lost");
    if escape {
        harness.key_press(egui::Key::Escape);
        harness.run();
    } else {
        click(&mut harness, "Cancel");
    }

    assert!(harness.query_by_label(QUESTION).is_none());
    assert_eq!(line(&harness), before);
    harness.get_by_role_and_label(Role::Button, BUTTON);
    assert!(rebase_stopped(&dir.join("a")));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_discard_opens_the_file_with_the_remotes_lines() {
    let dir = remote_and_clones("ui-conflict-discard", "Alpha\n");
    let mut harness = conflicted(&dir, false);
    let remote = head(&dir.join("remote"));

    discard(&mut harness);

    assert_eq!(rows(&harness), ["Alpha from b"]);
    assert!(harness.query_by_label(BUTTON).is_none());
    assert_eq!(harness.state().file().unwrap().error, None);
    assert_eq!(head(&dir.join("a")), remote);
    assert_eq!(head(&dir.join("remote")), remote);
    assert!(!rebase_stopped(&dir.join("a")));

    harness.state_mut().new_item = "Beta".to_owned();
    harness.state_mut().add_item();
    settle(&mut harness);
    harness.state_mut().sync_now(Instant::now());
    settle(&mut harness);
    let pushed = git(&dir.join("remote"), &["show", "HEAD:todo.txt"]);
    assert!(pushed.contains("Beta"), "{pushed}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_discard_that_cannot_reset_says_why_and_keeps_the_button() {
    let dir = remote_and_clones("ui-conflict-failed", "Alpha\n");
    let branch = git(&dir.join("a"), &["symbolic-ref", "--short", "HEAD"]);
    let mut harness = conflicted(&dir, false);
    git(
        &dir.join("a"),
        &["config", "--unset", &format!("branch.{branch}.merge")],
    );

    discard(&mut harness);

    let reason = line(&harness);
    assert!(
        reason.starts_with("Could not discard the changes: "),
        "{reason}"
    );
    harness.get_by_label(reason);
    harness.get_by_role_and_label(Role::Button, BUTTON);
    assert!(harness.state().library().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// A real Pijul conflict needs process-wide environment variables, so the tab is set by hand.
#[test]
fn a_pijul_conflict_offers_the_discard_while_no_other_runs() {
    let dir = temp_dir("ui-conflict-pijul");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    close_by_conflict(harness.state_mut(), Vcs::Pijul);
    harness.run();
    let button = harness.get_by_role_and_label(Role::Button, BUTTON);
    assert!(!button.accesskit_node().is_disabled());

    harness.state_mut().discarding = Some(dir.join("other"));
    harness.run();
    let button = harness.get_by_role_and_label(Role::Button, BUTTON);
    assert!(button.accesskit_node().is_disabled());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn after_a_discard_a_file_that_is_gone_stays_closed_with_the_reason() {
    let dir = temp_dir("ui-conflict-gone");
    let mut app = app_with(&dir, "Alpha\n");
    let gone = dir.join("new.txt");
    std::fs::write(&gone, "Bravo\n").unwrap();
    app.files
        .push(OpenFile::loaded(load_library(&gone).unwrap(), None));
    close_by_conflict(&mut app, Vcs::Git);
    app.active = Some(app.files[1].path.clone());
    close_by_conflict(&mut app, Vcs::Git);
    let root = app.files[0].conflict.as_ref().unwrap().root.clone();
    std::fs::remove_file(&gone).unwrap();

    app.discarded(&root, Ok(()));

    let [kept, gone] = app.files.as_slice() else {
        panic!("two tabs");
    };
    assert!(kept.library.is_some() && kept.error.is_none() && kept.conflict.is_none());
    assert!(gone.library.is_none() && gone.error.is_some() && gone.conflict.is_none());
    let _ = std::fs::remove_dir_all(dir);
}
