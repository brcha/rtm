use rstest::rstest;
use rtmsync::{Error, HostKey};

use super::Failure;

fn host_key() -> HostKey {
    HostKey {
        host: "example.com".to_owned(),
        fingerprint: "SHA256:abc".to_owned(),
    }
}

#[rstest]
#[case::no_credentials(Error::CredentialsMissing, Failure::NoCredentials)]
#[case::refused(Error::CredentialsRefused, Failure::Refused)]
#[case::host_key(Error::UntrustedHostKey(host_key()), Failure::HostKey(host_key()))]
#[case::certificate(Error::Certificate("expired".into()), Failure::Certificate("expired".to_owned()))]
#[case::unavailable(Error::Unavailable("no git".into()), Failure::Other("no git".to_owned()))]
#[case::failed(Error::Failed("rejected".into()), Failure::Other("rejected".to_owned()))]
#[case::timeout(Error::Timeout("too slow".into()), Failure::Other("too slow".to_owned()))]
#[case::conflict(
    Error::Conflict,
    Failure::Other("the repository has conflicts to resolve by hand".to_owned())
)]
fn an_error_keeps_its_kind_and_text(#[case] error: Error, #[case] kind: Failure) {
    let text = error.to_string();
    let failure = Failure::from(error);
    assert_eq!(failure, kind);
    assert_eq!(failure.to_string(), text);
}
