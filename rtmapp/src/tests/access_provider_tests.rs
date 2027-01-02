use rstest::rstest;
use rtmsync::Access as _;

use super::support_tests::*;
use super::*;
use crate::creds::Secret;

const ADDRESS: &str = "git@example.com:todo.git";

#[test]
fn the_ssh_key_is_given_only_while_the_lock_is_open() {
    let dir = scratch("provider-key");
    let phone = Phone::default();
    phone.make_store(&dir);
    let access = phone.lock(&dir);
    assert!(
        access
            .credentials(ADDRESS, CredentialKind::SshKey)
            .is_none()
    );
    access.open(false).unwrap();
    assert_eq!(access.poll(), Some(Event::Opened));
    let Some(Credentials::SshKey(key)) = access.credentials(ADDRESS, CredentialKind::SshKey) else {
        panic!("no SSH key");
    };
    assert!(key.starts_with("-----BEGIN PRIVATE KEY-----\n"));
    let _ = std::fs::remove_dir_all(dir);
}

const HTTPS: &str = "https://example.com/todo.git";

fn token(url: &str, user: &str, secret: &str) -> Token {
    Token {
        url: url.to_owned(),
        user: user.to_owned(),
        secret: Secret(secret.to_owned()),
    }
}

/// The lock over a made store, open.
fn open_lock(dir: &std::path::Path) -> Access {
    let access = Phone::default().lock(dir);
    access.prepare();
    assert_eq!(access.poll(), Some(Event::Opened));
    access
}

fn given(access: &Access, url: &str) -> Option<(String, String)> {
    match access.credentials(url, CredentialKind::Token)? {
        Credentials::Token { user, token } => Some((user, token)),
        Credentials::SshKey(_) => panic!("an SSH key for a token"),
    }
}

fn pair(user: &str, secret: &str) -> Option<(String, String)> {
    Some((user.to_owned(), secret.to_owned()))
}

#[rstest]
#[case::typed(HTTPS, "ann", "ann")]
#[case::typed_over_the_addresss("https://bob@example.com/todo.git", "ann", "ann")]
#[case::in_the_address("https://bob@example.com/todo.git", "", "bob")]
#[case::no_password_of_the_address("https://bob:pw@example.com/todo.git", "", "bob")]
#[case::none(HTTPS, "", "git")]
#[case::an_at_in_the_path("https://example.com/a@b/todo.git", "", "git")]
fn a_saved_token_comes_with_a_user_name(
    #[case] url: &str,
    #[case] typed: &str,
    #[case] user: &str,
) {
    let dir = scratch("provider-user");
    let access = open_lock(&dir);
    access
        .save_token("work", token(url, typed, "s3cret"))
        .unwrap();
    assert_eq!(given(&access, url), pair(user, "s3cret"));
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::another_address("https://example.com/other.git")]
#[case::another_host("https://evil.example/todo.git")]
#[case::without_tls("http://example.com/todo.git")]
#[case::another_port("https://example.com:8443/todo.git")]
#[case::another_case_of_path("https://example.com/Todo.git")]
#[case::under_the_path("https://example.com/todo.git/other")]
fn a_token_goes_only_to_its_https_address(#[case] url: &str) {
    let dir = scratch("provider-address");
    let access = open_lock(&dir);
    let plain = "http://example.com/todo.git";
    access
        .save_token("work", token(HTTPS, "", "saved"))
        .unwrap();
    access.save_token("old", token(plain, "", "plain")).unwrap();
    access.set_clone_token(Some(token(HTTPS, "", "cloning")));
    assert_eq!(given(&access, url), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::scheme_and_host("HTTPS://Example.com/todo.git", HTTPS)]
#[case::default_port("https://example.com:443/todo.git", HTTPS)]
#[case::redirected_to_dot_git("https://example.com/todo", HTTPS)]
#[case::trailing_slash("https://example.com/todo.git/", HTTPS)]
#[case::with_a_user(
    "https://bob@example.com:443/todo.git",
    "https://bob@example.com/todo.git"
)]
fn a_token_is_found_by_the_address_git_asks_with(#[case] saved: &str, #[case] asked: &str) {
    let dir = scratch("provider-rewritten");
    let access = open_lock(&dir);
    access
        .save_token("work", token(saved, "ann", "s3cret"))
        .unwrap();
    assert_eq!(given(&access, asked), pair("ann", "s3cret"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_token_is_saved_after_its_clone_and_given_only_while_the_lock_is_open() {
    let dir = scratch("provider-clone-token");
    let access = open_lock(&dir);
    access.set_clone_token(Some(token(HTTPS, "", "s3cret")));
    assert_eq!(given(&access, HTTPS), pair("git", "s3cret"));
    assert!(!access.has_token("work"));
    access.keep_clone_token("work").unwrap();

    let access = Phone::default().lock(&dir);
    assert!(access.has_token("work"));
    assert_eq!(given(&access, HTTPS), None);
    let closed = access.save_token("home", token(HTTPS, "", "other"));
    assert!(closed.is_err());
    access.open(false).unwrap();
    assert_eq!(access.poll(), Some(Event::Opened));
    assert_eq!(given(&access, HTTPS), pair("git", "s3cret"));

    access.remove_token("work").unwrap();
    assert!(!access.has_token("work"));
    assert_eq!(given(&access, HTTPS), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_lost_key_takes_the_tokens_with_it() {
    let dir = scratch("provider-lost");
    open_lock(&dir)
        .save_token("work", token(HTTPS, "", "s3cret"))
        .unwrap();
    let phone = Phone::default();
    phone.switches().destroyed = true;
    let access = phone.lock(&dir);
    access.open(false).unwrap();
    assert_eq!(access.poll(), Some(Event::StartedOver));
    assert!(!access.has_token("work"));
    assert_eq!(access.poll(), Some(Event::Opened));
    assert_eq!(given(&access, HTTPS), None);
    assert!(!dir.join("tokens").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::accepted("example.com", "SHA256:abc", true)]
#[case::changed("example.com", "SHA256:other", false)]
#[case::unknown("other.example.com", "SHA256:abc", false)]
fn only_an_accepted_host_key_is_trusted(
    #[case] host: &str,
    #[case] fingerprint: &str,
    #[case] trusted: bool,
) {
    let dir = scratch("provider-hosts");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("known_hosts"), "example.com SHA256:abc\n").unwrap();
    let key = HostKey {
        host: host.to_owned(),
        fingerprint: fingerprint.to_owned(),
    };
    assert_eq!(Phone::default().lock(&dir).trusts(&key), trusted);
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::https("https://example.com/todo.git", Some(CredentialKind::Token))]
#[case::https_upper("HTTPS://example.com/todo.git", Some(CredentialKind::Token))]
#[case::ssh("ssh://git@example.com/todo.git", Some(CredentialKind::SshKey))]
#[case::scp("git@example.com:todo.git", Some(CredentialKind::SshKey))]
#[case::scp_without_user("example.com:todo.git", Some(CredentialKind::SshKey))]
#[case::http("http://example.com/todo.git", None)]
#[case::git("git://example.com/todo.git", None)]
#[case::path("/srv/todo.git", None)]
#[case::path_with_a_colon("../a:b", None)]
#[case::windows_drive("C:\\todo", None)]
fn an_address_asks_for_what_its_form_needs(
    #[case] address: &str,
    #[case] kind: Option<CredentialKind>,
) {
    assert_eq!(kind_of(address), kind);
}

#[test]
fn a_trusted_host_key_replaces_the_hosts_other_one_and_stays_after_a_restart() {
    let dir = scratch("provider-trust");
    let phone = Phone::default();
    let key = |host: &str, fingerprint: &str| HostKey {
        host: host.to_owned(),
        fingerprint: fingerprint.to_owned(),
    };
    let access = phone.lock(&dir);
    access.trust(key("a.example", "SHA256:old")).unwrap();
    access.trust(key("b.example", "SHA256:b")).unwrap();
    assert!(access.changed(&key("a.example", "SHA256:new")));
    assert!(!access.changed(&key("c.example", "SHA256:c")));
    access.trust(key("a.example", "SHA256:new")).unwrap();
    let access = phone.lock(&dir);
    assert!(access.trusts(&key("a.example", "SHA256:new")));
    assert!(access.trusts(&key("b.example", "SHA256:b")));
    assert!(!access.trusts(&key("a.example", "SHA256:old")));
    let _ = std::fs::remove_dir_all(dir);
}
