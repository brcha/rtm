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

fn token(url: &str) -> Token {
    Token {
        url: url.to_owned(),
        user: String::new(),
        secret: Secret("s3cret".to_owned()),
    }
}

#[test]
fn the_saved_tokens_read_back_by_repository_and_are_sealed() {
    let dir = scratch("store-tokens");
    let key = DataKey::new().unwrap();
    assert!(token_names(&dir).is_empty());
    let work = Token {
        user: "ann".to_owned(),
        ..token("https://example.com/work.git")
    };
    write_token(&dir, &key, "work", &work).unwrap();
    write_token(&dir, &key, "home", &token("https://example.com/home.git")).unwrap();
    // A file cut short is not a token.
    std::fs::write(dir.join("tokens").join(".work.tmp"), "half").unwrap();
    let sealed = std::fs::read(dir.join("tokens").join("work")).unwrap();
    assert!(!sealed.windows(6).any(|part| part == b"s3cret"));

    let saved = tokens(&dir, &key).unwrap().unwrap();
    assert_eq!(saved.len(), 2);
    assert_eq!(saved["work"], work);

    remove_token(&dir, "home").unwrap();
    remove_token(&dir, "home").unwrap();
    assert_eq!(token_names(&dir), HashSet::from(["work".to_owned()]));
    discard(&dir).unwrap();
    assert!(token_names(&dir).is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_token_opens_only_under_its_repositorys_name() {
    let dir = scratch("store-token-name");
    let key = DataKey::new().unwrap();
    write_token(&dir, &key, "work", &token("https://example.com/work.git")).unwrap();
    std::fs::rename(
        dir.join("tokens").join("work"),
        dir.join("tokens").join("home"),
    )
    .unwrap();
    assert_eq!(tokens(&dir, &key).unwrap(), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_token_is_not_printed() {
    let printed = format!("{:?}", token("https://example.com/work.git"));
    assert!(!printed.contains("s3cret"), "{printed}");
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
