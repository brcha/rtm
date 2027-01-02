use rstest::rstest;

use super::support_tests::*;
use super::*;

fn public_key(dir: &std::path::Path) -> String {
    std::fs::read_to_string(dir.join("ssh_key.pub")).unwrap()
}

#[test]
fn the_first_start_with_a_screen_lock_makes_the_store_and_opens_the_lock() {
    let dir = scratch("lock-make");
    let access = Phone::default().lock(&dir);
    access.prepare();
    assert!(!access.is_open());
    assert_eq!(access.poll(), Some(Event::Opened));
    assert!(access.is_open());
    for name in ["key", "ssh_key", "ssh_key.pub"] {
        assert!(dir.join(name).is_file(), "{name}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn nothing_is_made_without_a_screen_lock() {
    let dir = scratch("lock-none");
    let phone = Phone::default();
    phone.switches().secure = false;
    let access = phone.lock(&dir);
    access.prepare();
    assert_eq!(access.poll(), None);
    assert_eq!(access.open(true), Err(NO_SCREEN_LOCK.to_owned()));
    assert!(!dir.exists());
}

#[test]
fn a_try_with_no_prompt_opens_the_lock() {
    let dir = scratch("lock-silent");
    let phone = Phone::default();
    phone.make_store(&dir);
    phone.switches().accepts = false;
    let access = phone.lock(&dir);
    access.prepare();
    assert_eq!(access.poll(), None);
    access.open(false).unwrap();
    assert_eq!(access.poll(), Some(Event::Opened));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn after_a_dismissed_prompt_only_the_user_is_asked_again() {
    let dir = scratch("lock-dismiss");
    let phone = Phone::default();
    phone.make_store(&dir);
    {
        let mut switches = phone.switches();
        switches.silent = false;
        switches.accepts = false;
    }
    let access = phone.lock(&dir);
    for by_user in [false, false] {
        access.open(by_user).unwrap();
        assert_eq!(access.poll(), Some(Event::Refused));
    }
    assert!(!access.is_open());
    phone.switches().accepts = true;
    access.open(true).unwrap();
    assert_eq!(access.poll(), Some(Event::Opened));
    assert_eq!(phone.switches().tries, [true, false, true]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_request_of_the_user_during_a_try_with_no_prompt_asks_once_that_is_refused() {
    let dir = scratch("lock-again");
    let phone = Phone::default();
    phone.make_store(&dir);
    {
        let mut switches = phone.switches();
        switches.silent = false;
        switches.accepts = false;
    }
    let access = phone.lock(&dir);
    access.open(false).unwrap();
    assert_eq!(access.poll(), Some(Event::Refused));
    {
        let mut switches = phone.switches();
        switches.held = true;
        switches.accepts = true;
    }
    access.open(false).unwrap();
    access.open(true).unwrap();
    phone.switches().held = false;
    assert_eq!(access.poll(), None);
    assert_eq!(access.poll(), Some(Event::Opened));
    assert_eq!(phone.switches().tries, [true, false, true]);
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::phone_key_destroyed(true)]
#[case::file_changed(false)]
fn a_lost_store_is_made_again_and_keeps_the_host_keys(#[case] destroyed: bool) {
    let dir = scratch("lock-lost");
    let phone = Phone::default();
    phone.make_store(&dir);
    let old = public_key(&dir);
    std::fs::write(dir.join("known_hosts"), "example.com SHA256:abc\n").unwrap();
    if destroyed {
        phone.switches().destroyed = true;
    } else {
        std::fs::write(dir.join("ssh_key"), "not what was sealed").unwrap();
    }
    let access = phone.lock(&dir);
    access.open(false).unwrap();
    assert_eq!(access.poll(), Some(Event::StartedOver));
    assert!(!access.is_open());
    assert_eq!(access.poll(), Some(Event::Opened));
    assert_ne!(public_key(&dir), old);
    assert_eq!(
        std::fs::read_to_string(dir.join("known_hosts")).unwrap(),
        "example.com SHA256:abc\n"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::failed(FAILED, "no keystore", "no keystore")]
#[case::unknown(99, "", "the phone answered with the unknown code 99.")]
fn an_answer_that_is_no_result_says_why(#[case] code: i32, #[case] bytes: &str, #[case] why: &str) {
    let Answer::Failed(reason) = Answer::from_code(code, bytes.into()) else {
        panic!("not a failure");
    };
    assert_eq!(reason, why);
}
