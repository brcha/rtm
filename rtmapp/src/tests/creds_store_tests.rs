use rstest::rstest;

use super::*;
use crate::access::support_tests::scratch;

#[test]
fn a_sealed_text_opens_as_it_was() {
    let key = DataKey::new().unwrap();
    let sealed = key.seal("role", b"secret").unwrap();
    assert!(!sealed.windows(6).any(|part| part == b"secret"));
    assert_eq!(key.open("role", &sealed).unwrap(), b"secret");
    assert_ne!(key.seal("role", b"secret").unwrap(), sealed);
}

#[rstest]
#[case::a_changed_byte("role", false, true)]
#[case::another_role("other", false, false)]
#[case::another_key("role", true, false)]
fn a_sealed_text_opens_for_nothing_else(
    #[case] role: &str,
    #[case] another_key: bool,
    #[case] change: bool,
) {
    let key = DataKey::new().unwrap();
    let mut sealed = key.seal("role", b"secret").unwrap();
    if change {
        *sealed.last_mut().unwrap() ^= 1;
    }
    let key = if another_key {
        DataKey::new().unwrap()
    } else {
        key
    };
    assert_eq!(key.open(role, &sealed), None);
}

#[test]
fn the_accepted_host_keys_are_one_host_and_fingerprint_per_line() {
    let dir = scratch("store-hosts");
    assert!(known_hosts(&dir).is_empty());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("known_hosts"), "a.example SHA256:a\nb SHA256:b\n").unwrap();
    let hosts: Vec<_> = known_hosts(&dir)
        .into_iter()
        .map(|key| (key.host, key.fingerprint))
        .collect();
    assert_eq!(
        hosts,
        [("a.example", "SHA256:a"), ("b", "SHA256:b")]
            .map(|(host, print)| (host.to_owned(), print.to_owned()))
    );
    let _ = std::fs::remove_dir_all(dir);
}
