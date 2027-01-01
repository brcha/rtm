//! The app as on a phone, with the stand-in for its lock, on a clone under `repos/`.

use super::support_tests::*;
use super::*;
use crate::access::support_tests::Phone;
use crate::config::RepoEntry;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use rstest::rstest;

const SSH: &str = "git@example.com:work.git";
const LOCKED: &str = "Not synced: unlock needed. Sync now asks for it.";

/// `remote_and_clones` with its clone `b` as `repos/work`.
fn phone_dir(name: &str) -> PathBuf {
    let dir = remote_and_clones(name, "Alpha\n");
    std::fs::create_dir(dir.join("repos")).unwrap();
    std::fs::rename(dir.join("b"), dir.join("repos").join("work")).unwrap();
    dir
}

/// A phone whose store is made and whose lock opens only at a prompt, which is dismissed.
fn locked_phone(dir: &Path) -> Phone {
    let phone = Phone::default();
    phone.make_store(&dir.join("creds"));
    let mut switches = phone.switches();
    switches.silent = false;
    switches.accepts = false;
    drop(switches);
    phone
}

/// The app on `phone` and the file of `repos/work`, which the config lists under `address`.
fn start(dir: &Path, address: &str, phone: &Phone) -> Harness<'static, App> {
    let config_path = dir.join("config.toml");
    let file = dir.join("repos").join("work").join("todo.txt");
    AppConfig {
        file_name: Some(file.to_string_lossy().into_owned()),
        sync: true,
        check_for_updates: false,
        repos: vec![RepoEntry {
            name: "work".to_owned(),
            url: address.to_owned(),
        }],
        ..AppConfig::default()
    }
    .save(&config_path)
    .unwrap();
    let keystore: Box<dyn Keystore> = Box::new(phone.clone());
    Harness::builder()
        .with_size(WIDE)
        .with_max_steps(60)
        .build_eframe(|cc| {
            let url = closed_url();
            let mut app = App::with_config(cc, config_path, url, LockDir::Shared, Some(keystore));
            app.mobile = true;
            app
        })
}

/// `wait_idle` through the phone's answers, after which a waiting sync is queued.
fn rest(harness: &mut Harness<'_, App>) {
    wait_idle(harness);
    harness.run_steps(3);
    wait_idle(harness);
    assert!(harness.state().repos.iter().all(|repo| !repo.waiting));
    harness.run();
}

fn add(harness: &mut Harness<'_, App>, item: &str) {
    let app = harness.state_mut();
    app.new_item = item.to_owned();
    app.add_item();
    rest(harness);
}

fn status<'a>(harness: &'a Harness<'_, App>) -> Option<&'a str> {
    harness.state().repos.first()?.status.as_deref()
}

fn pushed(dir: &Path) -> String {
    git(&dir.join("remote"), &["show", "HEAD:todo.txt"])
}

#[test]
fn the_first_automatic_sync_asks_a_later_one_does_not_and_sync_now_does() {
    let dir = phone_dir("ui-access-ask");
    let phone = locked_phone(&dir);
    let mut harness = start(&dir, SSH, &phone);
    rest(&mut harness);
    assert_eq!(phone.switches().tries, [true]);
    harness.get_by_label(LOCKED);

    // The file stays usable, and its commit unpushed.
    add(&mut harness, "Beta");
    harness
        .state_mut()
        .tick(Instant::now() + Duration::from_secs(3600));
    rest(&mut harness);
    assert_eq!(phone.switches().tries, [true, false]);
    assert_eq!(status(&harness), Some(LOCKED));
    assert!(!pushed(&dir).contains("Beta"));

    phone.switches().accepts = true;
    harness.get_by_label("Sync now").click();
    rest(&mut harness);
    assert_eq!(phone.switches().tries, [true, false, true]);
    assert_eq!(status(&harness), None);
    assert!(pushed(&dir).contains("Beta"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_repository_whose_address_needs_no_key_syncs_without_the_lock() {
    let dir = phone_dir("ui-access-https");
    let phone = locked_phone(&dir);
    let mut harness = start(&dir, "https://example.com/work.git", &phone);
    rest(&mut harness);
    add(&mut harness, "Beta");
    harness.get_by_label("Sync now").click();
    rest(&mut harness);
    assert!(phone.switches().tries.is_empty());
    assert_eq!(status(&harness), None);
    assert!(pushed(&dir).contains("Beta"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn without_a_screen_lock_the_line_says_to_set_one() {
    let dir = phone_dir("ui-access-no-lock");
    let phone = Phone::default();
    phone.switches().secure = false;
    let mut harness = start(&dir, SSH, &phone);
    rest(&mut harness);
    assert_eq!(
        status(&harness),
        Some("Not synced: set a screen lock on this phone; the key and tokens are kept behind it.")
    );
    assert!(!dir.join("creds").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::closing_its_tab(false)]
#[case::exit(true)]
fn leaving_neither_asks_nor_waits(#[case] exit: bool) {
    let dir = phone_dir("ui-access-leave");
    let phone = locked_phone(&dir);
    let mut harness = start(&dir, SSH, &phone);
    rest(&mut harness);
    add(&mut harness, "Beta");
    if exit {
        eframe::App::on_exit(harness.state_mut());
    } else {
        let path = harness.state().active.clone().unwrap();
        harness.state_mut().close(&path);
        rest(&mut harness);
        assert!(harness.state().files.is_empty());
    }
    assert_eq!(phone.switches().tries, [true]);
    assert!(!pushed(&dir).contains("Beta"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_destroyed_key_is_said_on_the_app_line_and_the_sync_runs_with_the_new_one() {
    let dir = phone_dir("ui-access-destroyed");
    let phone = Phone::default();
    phone.make_store(&dir.join("creds"));
    phone.switches().destroyed = true;
    let mut harness = start(&dir, SSH, &phone);
    rest(&mut harness);
    assert_eq!(harness.state().error.as_deref(), Some(STORE_LOST));
    assert_eq!(status(&harness), None);
    let _ = std::fs::remove_dir_all(dir);
}
