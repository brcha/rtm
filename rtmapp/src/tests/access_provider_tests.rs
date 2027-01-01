use rstest::rstest;
use rtmsync::Access as _;

use super::support_tests::*;
use super::*;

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
