//! The app as on a phone, with the stand-in for its lock, on a clone under `repos/`.

use super::support_tests::*;
use super::*;
use crate::access::support_tests::Phone;
use crate::config::RepoEntry;
use crate::creds::{Secret, Token};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{Queryable, by};
use rstest::rstest;
use rtmsync::Identity;

const SSH: &str = "git@example.com:work.git";
const LOCKED_LINE: &str = "Not synced: unlock needed. Sync now asks for it.";
const KEY_FIELD: &str = "App's public key";
const HTTPS: &str = "https://example.com/work.git";
const USER_FIELD: &str = "User name (optional)";
const SETUP_TOKEN_FIELD: &str = "Token (optional)";

/// `remote_and_clones` with its clone `b` as `repos/work`.
pub(super) fn phone_dir(name: &str) -> PathBuf {
    let dir = remote_and_clones(name, "Alpha\n");
    std::fs::create_dir(dir.join("repos")).unwrap();
    std::fs::rename(dir.join("b"), dir.join("repos").join("work")).unwrap();
    dir
}

/// A phone whose store is made and whose lock opens only at a prompt, which is dismissed.
pub(super) fn locked_phone(dir: &Path) -> Phone {
    let phone = Phone::default();
    phone.make_store(&dir.join("creds"));
    let mut switches = phone.switches();
    switches.silent = false;
    switches.accepts = false;
    drop(switches);
    phone
}

/// The app on `phone`, if any, and the file of `repos/work`, which the config lists under
/// `address`.
fn start(dir: &Path, address: &str, phone: Option<&Phone>) -> Harness<'static, App> {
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
    let keystore = phone.map(|phone| Box::new(phone.clone()) as Box<dyn Keystore>);
    Harness::builder()
        .with_size(WIDE)
        .with_max_steps(60)
        .build_eframe(|cc| {
            let url = closed_url();
            let mut app = App::with_config(cc, config_path, url, LockDir::Shared, keystore);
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
    let mut harness = start(&dir, SSH, Some(&phone));
    rest(&mut harness);
    assert_eq!(phone.switches().tries, [true]);
    harness.get_by_label(LOCKED_LINE);

    // The file stays usable, and its commit unpushed.
    add(&mut harness, "Beta");
    harness
        .state_mut()
        .tick(Instant::now() + Duration::from_secs(3600));
    rest(&mut harness);
    assert_eq!(phone.switches().tries, [true, false]);
    assert_eq!(status(&harness), Some(LOCKED_LINE));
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
fn leaving_with_a_closed_lock_syncs_nothing_and_asks_nothing() {
    let dir = phone_dir("ui-access-leave");
    let phone = locked_phone(&dir);
    let mut harness = start(&dir, SSH, Some(&phone));
    rest(&mut harness);
    add(&mut harness, "Beta");
    // The line of the first sync, which did ask.
    harness.state_mut().repos[0].status = None;

    harness.state().handles.leave.ask();
    harness.step();
    let app = harness.state();
    assert!(app.handles.leave.wait_handled(Duration::ZERO));
    assert!(!app.repos[0].worker.syncing());
    assert!(!app.repos[0].waiting);
    assert_eq!(phone.switches().tries, [true]);
    assert_eq!(status(&harness), None);
    assert!(!pushed(&dir).contains("Beta"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_repository_whose_address_needs_no_key_syncs_without_the_lock() {
    let dir = phone_dir("ui-access-https");
    let phone = locked_phone(&dir);
    let mut harness = start(&dir, "https://example.com/work.git", Some(&phone));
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
    let mut harness = start(&dir, SSH, Some(&phone));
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
    let mut harness = start(&dir, SSH, Some(&phone));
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
    let mut harness = start(&dir, SSH, Some(&phone));
    rest(&mut harness);
    assert_eq!(harness.state().error.as_deref(), Some(STORE_LOST));
    assert_eq!(status(&harness), None);
    let _ = std::fs::remove_dir_all(dir);
}

/// The app of `start` at rest, with the Files dialog open and a default identity.
pub(super) fn dialog(dir: &Path, phone: Option<&Phone>) -> Harness<'static, App> {
    dialog_at(dir, SSH, phone)
}

fn dialog_at(dir: &Path, address: &str, phone: Option<&Phone>) -> Harness<'static, App> {
    let mut harness = start(dir, address, phone);
    rest(&mut harness);
    let app = harness.state_mut();
    app.identity = Some(Some(Identity {
        name: "Ann".to_owned(),
        email: "ann@example.com".to_owned(),
    }));
    app.file_list = Some(FilesForm::default());
    app.read_files();
    harness.run();
    harness
}

fn click(harness: &mut Harness<'_, App>, button: &str) {
    harness.get_by_role_and_label(Role::Button, button).click();
    harness.run_steps(2);
}

fn add_repository(harness: &mut Harness<'_, App>, address: &str) {
    click(harness, "Add repository…");
    type_into(harness, "Repository address", address);
}

fn form_error<'a>(harness: &'a Harness<'_, App>) -> Option<&'a str> {
    harness.state().setup.as_ref()?.error.as_deref()
}

fn wait_for_clone(harness: &mut Harness<'_, App>) {
    wait_until(harness, |app| {
        app.setup.as_ref().is_some_and(|form| !form.cloning)
    });
}

/// An address of `scheme` nothing listens on, so a clone of it fails without reaching the network.
fn closed(scheme: &str) -> String {
    closed_url()
        .replace("http://", scheme)
        .replace("releases.json", "new.git")
}

fn closed_ssh() -> String {
    closed("ssh://git@")
}

fn type_secret(harness: &mut Harness<'_, App>, field: &str, text: &str) {
    let input = harness.get_by_role_and_label(Role::PasswordInput, field);
    input.focus();
    input.type_text(text);
    harness.run_steps(2);
}

/// Whether any node of the accessibility tree holds `text` as its value.
fn shows(harness: &Harness<'_, App>, text: &str) -> bool {
    let holds = by().predicate(|node| node.value().is_some_and(|value| value.contains(text)));
    harness.query_all(holds).next().is_some()
}

fn saved_token(dir: &Path) -> bool {
    dir.join("creds").join("tokens").join("work").exists()
}

/// Makes the store of `phone` and saves a token for `repos/work` in it.
fn save_work_token(dir: &Path, phone: &Phone) {
    let access = phone.lock(&dir.join("creds"));
    access.prepare();
    assert_eq!(access.poll(), Some(crate::access::Event::Opened));
    let token = Token {
        url: HTTPS.to_owned(),
        user: String::new(),
        secret: Secret("s3cret".to_owned()),
    };
    access.save_token("work", token).unwrap();
}

fn host_key(host: &str, fingerprint: &str) -> HostKey {
    HostKey {
        host: host.to_owned(),
        fingerprint: fingerprint.to_owned(),
    }
}

fn accepted_hosts(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("creds").join("known_hosts")).unwrap_or_default()
}

fn accept_host(dir: &Path, line: &str) {
    std::fs::create_dir_all(dir.join("creds")).unwrap();
    std::fs::write(dir.join("creds").join("known_hosts"), line).unwrap();
}

#[rstest]
#[case::scp("git@example.com:new.git", true)]
#[case::ssh("ssh://git@example.com/new.git", true)]
#[case::https("https://example.com/new.git", false)]
#[case::path("/srv/new.git", false)]
fn the_setup_form_shows_the_key_for_an_ssh_address(#[case] address: &str, #[case] shown: bool) {
    let dir = phone_dir("ui-access-form");
    let mut harness = dialog(&dir, Some(&Phone::default()));
    add_repository(&mut harness, address);
    let field = harness.query_by_role_and_label(Role::TextInput, KEY_FIELD);
    assert_eq!(field.is_some(), shown);
    let https = address.starts_with("https:");
    let user = harness.query_by_role_and_label(Role::TextInput, USER_FIELD);
    assert_eq!(user.is_some(), https);
    let token = harness.query_by_role_and_label(Role::PasswordInput, SETUP_TOKEN_FIELD);
    assert_eq!(token.is_some(), https);
    if let Some(field) = field {
        let key = field.value().unwrap();
        assert!(key.starts_with("ecdsa-sha2-nistp384 "), "{key}");
        harness
            .get_by_role_and_label(Role::Button, "Copy key")
            .click();
        let copied = (0..3).any(|_| {
            harness.step();
            let commands = &harness.output().platform_output.commands;
            commands.contains(&egui::OutputCommand::CopyText(key.clone()))
        });
        assert!(copied);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn without_the_lock_none_of_the_sign_in_shows() {
    let dir = phone_dir("ui-access-off");
    let mut harness = dialog(&dir, None);
    assert!(harness.query_by_label("Access to work").is_none());
    add_repository(&mut harness, HTTPS);
    assert!(harness.query_by_label(SETUP_TOKEN_FIELD).is_none());
    assert!(harness.query_by_label(USER_FIELD).is_none());
    type_into(&mut harness, "Repository address", "");
    harness.state_mut().setup = None;
    harness.run();
    add_repository(&mut harness, SSH);
    assert!(harness.query_by_label(KEY_FIELD).is_none());
    let key = harness.state().repos[0].key.clone();
    let failed = Done::NotSynced {
        failure: Failure::Refused,
        changed: Vec::new(),
    };
    harness.state_mut().handle(&key, failed);
    assert_eq!(
        status(&harness),
        Some(format!("Not synced: {}", Failure::Refused).as_str())
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::ssh("git@example.com:new.git")]
#[case::https("https://example.com/new.git")]
fn a_clone_is_refused_without_a_screen_lock(#[case] address: &str) {
    let dir = phone_dir("ui-access-clone-no-lock");
    let phone = Phone::default();
    phone.switches().secure = false;
    let mut harness = dialog(&dir, Some(&phone));
    add_repository(&mut harness, address);
    assert_eq!(form_error(&harness), Some(SCREEN_LOCK_NEEDED));
    click(&mut harness, "Clone");
    assert_eq!(form_error(&harness), Some(SCREEN_LOCK_NEEDED));
    assert!(harness.state().setup.as_ref().is_some_and(|f| !f.cloning));
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::accepted(true)]
#[case::dismissed(false)]
fn a_clone_over_ssh_asks_for_the_lock_and_starts_once_it_is_open(#[case] accepts: bool) {
    let dir = phone_dir("ui-access-clone");
    let phone = locked_phone(&dir);
    let mut harness = dialog(&dir, Some(&phone));
    phone.switches().accepts = accepts;
    add_repository(&mut harness, &closed_ssh());
    click(&mut harness, "Clone");
    wait_for_clone(&mut harness);
    assert_eq!(phone.switches().tries, [true, true]);
    // The clone of a closed port fails with Git's own error.
    let error = form_error(&harness).unwrap();
    assert_eq!(error == NOT_UNLOCKED, !accepts, "{error}");
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::unknown("", "Trust and clone")]
#[case::changed("127.0.0.1 SHA256:old\n", "Trust the new key")]
fn a_clone_that_meets_a_host_key_asks_and_clones_again(
    #[case] accepted: &str,
    #[case] button: &str,
) {
    let dir = phone_dir("ui-access-host");
    accept_host(&dir, accepted);
    let mut harness = dialog(&dir, Some(&Phone::default()));
    let address = closed_ssh();
    add_repository(&mut harness, &address);
    harness.state_mut().handle_repo_answer(Answer::Cloned {
        name: "new".to_owned(),
        url: address,
        result: Err(Failure::HostKey(host_key("127.0.0.1", "SHA256:new"))),
    });
    harness.run();
    harness.get_by_label("SHA256:new");
    assert_eq!(form_error(&harness), None);
    click(&mut harness, button);
    wait_for_clone(&mut harness);
    assert_eq!(accepted_hosts(&dir), "127.0.0.1 SHA256:new\n");
    assert!(harness.query_by_label("SHA256:new").is_none());
    assert!(form_error(&harness).is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::refused(SSH, Failure::Refused, CLONE_KEY_REFUSED)]
#[case::no_token(HTTPS, Failure::NoCredentials, CLONE_NO_TOKEN)]
#[case::token_refused(HTTPS, Failure::Refused, CLONE_TOKEN_REFUSED)]
#[case::certificate(
    SSH,
    Failure::Certificate("expired".to_owned()),
    "the server's certificate could not be verified: expired"
)]
#[case::other(SSH, Failure::Other("disk full".to_owned()), "disk full")]
fn a_clone_that_fails_says_why(
    #[case] address: &str,
    #[case] failure: Failure,
    #[case] line: &str,
) {
    let dir = phone_dir("ui-access-clone-failed");
    let mut harness = dialog(&dir, Some(&Phone::default()));
    add_repository(&mut harness, address);
    harness.state_mut().handle_repo_answer(Answer::Cloned {
        name: "new".to_owned(),
        url: address.to_owned(),
        result: Err(failure),
    });
    assert_eq!(form_error(&harness), Some(line));
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::no_credentials(Failure::NoCredentials, "unlock needed. Sync now asks for it.")]
#[case::refused(Failure::Refused, KEY_REFUSED)]
#[case::unknown_host(
    Failure::HostKey(host_key("other.example", "SHA256:new")),
    "the host key of other.example is not trusted yet. Check it under Files, Access…."
)]
#[case::changed_host(
    Failure::HostKey(host_key("example.com", "SHA256:new")),
    "the host key of example.com has changed. See Files, Access…."
)]
#[case::certificate(
    Failure::Certificate("expired".to_owned()),
    "the server's certificate could not be verified: expired"
)]
#[case::other(Failure::Other("disk full".to_owned()), "disk full")]
fn each_failure_of_a_sync_has_its_line(#[case] failure: Failure, #[case] line: &str) {
    let dir = phone_dir("ui-access-lines");
    accept_host(&dir, "example.com SHA256:old\n");
    let mut harness = start(&dir, SSH, Some(&Phone::default()));
    rest(&mut harness);
    let key = harness.state().repos[0].key.clone();
    let failed = Done::NotSynced {
        failure,
        changed: Vec::new(),
    };
    harness.state_mut().handle(&key, failed);
    assert_eq!(
        status(&harness),
        Some(format!("Not synced: {line}").as_str())
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::succeeded(true)]
#[case::failed(false)]
fn the_token_typed_for_a_clone_is_saved_once_it_succeeded(#[case] succeeded: bool) {
    let dir = phone_dir("ui-access-clone-token");
    let mut harness = dialog(&dir, Some(&Phone::default()));
    let address = closed("https://");
    add_repository(&mut harness, &address);
    type_into(&mut harness, USER_FIELD, "ann");
    type_secret(&mut harness, SETUP_TOKEN_FIELD, "s3cret");
    assert!(shows(&harness, "ann"));
    assert!(!shows(&harness, "s3cret"));

    // No frame runs between the two, so the clone's own answer comes too late to count.
    harness.state_mut().start_clone();
    harness.state_mut().handle_repo_answer(Answer::Cloned {
        name: "new".to_owned(),
        url: address,
        result: succeeded.then_some(()).ok_or(Failure::Refused),
    });
    let tokens = dir.join("creds").join("tokens");
    assert_eq!(tokens.join("new").exists(), succeeded);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_repository_with_a_saved_token_waits_for_the_lock() {
    let dir = phone_dir("ui-access-saved-token");
    let phone = Phone::default();
    save_work_token(&dir, &phone);
    phone.switches().silent = false;
    phone.switches().accepts = false;
    let mut harness = dialog_at(&dir, HTTPS, Some(&phone));
    assert_eq!(phone.switches().tries, [true]);
    assert_eq!(status(&harness), Some(LOCKED_LINE));

    // Setting it up again clones with that token, so it asks first.
    harness.state_mut().setup = Some(SetupForm::again("work".to_owned(), HTTPS.to_owned()));
    harness.state_mut().start_clone();
    wait_for_clone(&mut harness);
    assert_eq!(phone.switches().tries, [true, true]);
    assert_eq!(form_error(&harness), Some(NOT_UNLOCKED));
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::accepted(true)]
#[case::dismissed(false)]
fn access_saves_a_token_once_the_lock_is_open_and_removes_it(#[case] accepts: bool) {
    let dir = phone_dir("ui-access-token");
    let phone = locked_phone(&dir);
    phone.switches().accepts = accepts;
    let mut harness = dialog_at(&dir, HTTPS, Some(&phone));
    click(&mut harness, "Access to work");
    harness.get_by_label("No token is saved.");
    harness.run();
    click(&mut harness, "Save");
    harness.get_by_label("Enter a token.");
    assert!(phone.switches().tries.is_empty());

    type_secret(&mut harness, "Token", "s3cret");
    harness.run();
    click(&mut harness, "Save");
    rest(&mut harness);
    assert_eq!(phone.switches().tries, [true]);
    assert_eq!(saved_token(&dir), accepts);
    if !accepts {
        harness.get_by_label(TOKEN_NOT_UNLOCKED);
    } else {
        harness.get_by_label("A token is saved.");
        assert!(
            harness
                .state()
                .file_list
                .as_ref()
                .unwrap()
                .token
                .0
                .is_empty()
        );
        click(&mut harness, "Remove token");
        harness.run();
        harness.get_by_label("No token is saved.");
        assert!(!saved_token(&dir));
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::no_credentials(Failure::NoCredentials, NO_TOKEN)]
#[case::refused(Failure::Refused, TOKEN_REFUSED)]
fn a_sync_that_wants_another_token_says_so(#[case] failure: Failure, #[case] line: &str) {
    let dir = phone_dir("ui-access-token-lines");
    let mut harness = start(&dir, HTTPS, Some(&Phone::default()));
    rest(&mut harness);
    let key = harness.state().repos[0].key.clone();
    let failed = Done::NotSynced {
        failure,
        changed: Vec::new(),
    };
    harness.state_mut().handle(&key, failed);
    assert_eq!(
        status(&harness),
        Some(format!("Not synced: {line}").as_str())
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn removing_a_repository_removes_its_token() {
    let dir = phone_dir("ui-access-token-removed");
    let phone = Phone::default();
    save_work_token(&dir, &phone);
    let mut harness = dialog_at(&dir, HTTPS, Some(&phone));
    harness.state_mut().handle_repo_answer(Answer::Removed {
        name: "work".to_owned(),
        result: Ok(()),
    });
    assert!(!saved_token(&dir));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn access_shows_the_key_and_the_host_key_a_sync_met_and_syncs_once_it_is_trusted() {
    let dir = phone_dir("ui-access-view");
    let mut harness = dialog(&dir, Some(&Phone::default()));
    let key = harness.state().repos[0].key.clone();
    let failed = Done::NotSynced {
        failure: Failure::HostKey(host_key("example.com", "SHA256:new")),
        changed: Vec::new(),
    };
    harness.state_mut().handle(&key, failed);
    click(&mut harness, "Access to work");
    harness.get_by_role_and_label(Role::TextInput, KEY_FIELD);
    harness.get_by_label("SHA256:new");
    // The dialog moves to its place for the new height before a click can land.
    harness.run();
    click(&mut harness, "Trust this key");
    rest(&mut harness);
    assert_eq!(accepted_hosts(&dir), "example.com SHA256:new\n");
    assert_eq!(status(&harness), None);
    assert!(harness.query_by_label("SHA256:new").is_none());
    click(&mut harness, "Back");
    harness.get_by_role_and_label(Role::Button, "Access to work");
    let _ = std::fs::remove_dir_all(dir);
}
