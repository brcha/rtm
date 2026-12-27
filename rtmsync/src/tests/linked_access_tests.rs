//! The rules that answer libgit2's requests for credentials and host keys, and how a failed
//! fetch or push is told apart. Local remotes ask for neither, so the rules run on their own.

use std::sync::atomic::{AtomicU32, Ordering};

use super::*;
use rstest::rstest;

/// A provider that gives what it holds and counts how often it was asked.
#[derive(Default)]
struct Provider {
    token: Option<(&'static str, &'static str)>,
    key: Option<&'static str>,
    trusts: bool,
    asked: AtomicU32,
}

impl Access for Provider {
    fn credentials(&self, _: &str, kind: CredentialKind) -> Option<Credentials> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        match kind {
            CredentialKind::Token => self.token.map(|(user, token)| Credentials::Token {
                user: user.into(),
                token: token.into(),
            }),
            CredentialKind::SshKey => self.key.map(|key| Credentials::SshKey(key.into())),
        }
    }

    fn trusts(&self, _: &HostKey) -> bool {
        self.trusts
    }
}

fn ask(
    access: Option<&dyn Access>,
    asked: &mut Asked,
    user: Option<&str>,
    accepts: CredentialType,
) -> Option<Answer> {
    credentials_rule(access, asked, "https://example.com/repo", user, accepts)
}

#[test]
fn a_user_name_request_is_answered_and_not_counted() {
    let provider = Provider::default();
    let mut asked = Asked::default();
    let named = ask(
        Some(&provider),
        &mut asked,
        Some("alice"),
        CredentialType::USERNAME,
    );
    assert!(matches!(named, Some(Answer::User(user)) if user == "alice"));
    let unnamed = ask(Some(&provider), &mut asked, None, CredentialType::USERNAME);
    assert!(matches!(unnamed, Some(Answer::User(user)) if user == "git"));
    assert_eq!(asked.requests, 0);
    assert_eq!(provider.asked.load(Ordering::SeqCst), 0);
}

#[test]
fn a_key_is_given_with_the_address_user_else_git() {
    let provider = Provider {
        key: Some("the key"),
        ..Provider::default()
    };
    let accepts = CredentialType::SSH_KEY | CredentialType::SSH_MEMORY;
    let named = ask(Some(&provider), &mut Asked::default(), Some("bob"), accepts);
    assert!(matches!(named, Some(Answer::Key { user, key }) if user == "bob" && key == "the key"));
    let unnamed = ask(Some(&provider), &mut Asked::default(), None, accepts);
    assert!(matches!(unnamed, Some(Answer::Key { user, .. }) if user == "git"));
}

#[test]
fn a_token_is_given_with_the_providers_user() {
    let provider = Provider {
        token: Some(("carol", "the token")),
        ..Provider::default()
    };
    let answer = ask(
        Some(&provider),
        &mut Asked::default(),
        Some("ignored"),
        CredentialType::USER_PASS_PLAINTEXT,
    );
    let Some(Answer::Token { user, token }) = answer else {
        panic!("a token is given");
    };
    assert_eq!((user.as_str(), token.as_str()), ("carol", "the token"));
}

#[rstest]
#[case::no_provider(None)]
#[case::an_empty_provider(Some(Provider::default()))]
#[case::a_provider_of_the_other_kind(Some(Provider {
    token: Some(("carol", "the token")),
    ..Provider::default()
}))]
fn nothing_to_give_is_missing_credentials(#[case] provider: Option<Provider>) {
    let mut asked = Asked::default();
    let access = provider.as_ref().map(|provider| provider as &dyn Access);
    assert!(ask(access, &mut asked, None, CredentialType::SSH_MEMORY).is_none());
    assert!(matches!(
        asked.verdict,
        Some(LinkedError::CredentialsMissing)
    ));
}

#[test]
fn a_remote_that_accepts_nothing_the_provider_gives_fails_without_a_verdict() {
    let provider = Provider::default();
    let mut asked = Asked::default();
    assert!(ask(Some(&provider), &mut asked, None, CredentialType::DEFAULT).is_none());
    assert!(asked.verdict.is_none());
    assert_eq!(provider.asked.load(Ordering::SeqCst), 0);
}

#[test]
fn the_second_request_is_refused_without_asking_the_provider() {
    let provider = Provider {
        token: Some(("carol", "the token")),
        ..Provider::default()
    };
    let mut asked = Asked::default();
    let accepts = CredentialType::USER_PASS_PLAINTEXT;
    assert!(ask(Some(&provider), &mut asked, None, accepts).is_some());
    // The user name request between the two does not count.
    assert!(ask(Some(&provider), &mut asked, None, CredentialType::USERNAME).is_some());
    assert!(ask(Some(&provider), &mut asked, None, accepts).is_none());
    assert!(matches!(
        asked.verdict,
        Some(LinkedError::CredentialsRefused)
    ));
    assert_eq!(provider.asked.load(Ordering::SeqCst), 1);
}

#[test]
fn a_trusted_host_key_is_accepted() {
    let provider = Provider {
        trusts: true,
        ..Provider::default()
    };
    let mut asked = Asked::default();
    assert!(host_key_rule(
        Some(&provider),
        &mut asked,
        "example.com",
        &[0; 32]
    ));
    assert!(asked.verdict.is_none());
}

#[rstest]
#[case::no_provider(None)]
#[case::a_provider_that_does_not_trust_it(Some(Provider::default()))]
fn an_untrusted_host_key_is_recorded_with_its_fingerprint(#[case] provider: Option<Provider>) {
    let mut asked = Asked::default();
    let access = provider.as_ref().map(|provider| provider as &dyn Access);
    assert!(!host_key_rule(access, &mut asked, "example.com", &[0; 32]));
    let Some(LinkedError::UntrustedHostKey(key)) = asked.verdict else {
        panic!("an untrusted host key is recorded");
    };
    assert_eq!(key.host, "example.com");
    assert_eq!(key.fingerprint, format!("SHA256:{}", "A".repeat(43)));
}

#[rstest]
#[case(b"", "")]
#[case(b"f", "Zg")]
#[case(b"fo", "Zm8")]
#[case(b"foo", "Zm9v")]
#[case(b"foob", "Zm9vYg")]
#[case(b"fooba", "Zm9vYmE")]
#[case(b"foobar", "Zm9vYmFy")]
#[case(&[0xfb, 0xff, 0xbf], "+/+/")]
fn base64_matches_the_rfc_4648_vectors_without_padding(
    #[case] plain: &[u8],
    #[case] encoded: &str,
) {
    assert_eq!(base64_unpadded(plain), encoded, "{plain:?}");
}

#[rstest]
#[case("ssh://git@example.com/repo.git", false)]
#[case("git@example.com:user/repo.git", false)]
#[case("git://example.com/repo.git", false)]
#[case("/a/local/path", false)]
#[case("https://example.com/repo.git", true)]
#[case("HTTPS://example.com/repo.git", true)]
#[case("http://example.com/repo.git", true)]
fn the_host_key_callback_is_for_remotes_that_are_not_http(
    #[case] address: &str,
    #[case] http: bool,
) {
    assert_eq!(is_http(address), http, "{address}");
}

fn error(code: ErrorCode) -> git2::Error {
    git2::Error::new(code, ErrorClass::Net, "libgit2's message")
}

#[test]
fn a_recorded_verdict_outranks_libgit2s_failure() {
    let asked = Asked {
        requests: 1,
        verdict: Some(LinkedError::CredentialsMissing),
    };
    let failed = failure(error(ErrorCode::Auth), asked);
    assert!(matches!(failed, LinkedError::CredentialsMissing));
}

#[test]
fn a_failure_is_told_by_its_code() {
    let certificate = failure(error(ErrorCode::Certificate), Asked::default());
    assert!(matches!(&certificate, LinkedError::Certificate(_)));
    let Error::Certificate(cause) = Error::from(certificate) else {
        panic!("a certificate failure keeps its own error");
    };
    assert_eq!(cause.to_string(), "libgit2's message");

    let asked = Asked {
        requests: 1,
        verdict: None,
    };
    assert!(matches!(
        failure(error(ErrorCode::Auth), asked),
        LinkedError::CredentialsRefused
    ));
    assert!(matches!(
        failure(error(ErrorCode::Auth), Asked::default()),
        LinkedError::CredentialsMissing
    ));
    // A TLS failure that carries no certificate code is an ordinary failure.
    assert!(matches!(
        failure(error(ErrorCode::GenericError), Asked::default()),
        LinkedError::Git(_)
    ));
}

#[test]
fn the_untrusted_host_key_error_names_the_host_and_the_fingerprint() {
    let mut asked = Asked::default();
    host_key_rule(None, &mut asked, "example.com", &[0; 32]);
    let Some(failed) = asked.verdict else {
        panic!("an untrusted host key is recorded");
    };
    let text = Error::from(failed).to_string();
    assert!(text.contains("example.com"), "{text}");
    assert!(text.contains(&"A".repeat(43)), "{text}");
}

#[rstest]
fn an_address_with_a_password_is_found(
    #[values(
        "https://user:token@example.com/repo.git",
        "ssh://git:secret@example.com/repo.git",
        "https://:token@example.com/repo.git"
    )]
    address: &str,
) {
    assert!(has_password(address), "{address}");
}

#[rstest]
fn an_address_without_a_password_is_not_found(
    #[values(
        "https://example.com/repo.git",
        "https://token@example.com/repo.git",
        "ssh://git@example.com:22/repo.git",
        "git@example.com:user/repo.git",
        "/a/local/path",
        "https://example.com/a@b:c",
        "https://[::1]/repo.git"
    )]
    address: &str,
) {
    assert!(!has_password(address), "{address}");
}
