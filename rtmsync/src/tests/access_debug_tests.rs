use super::*;

#[test]
fn a_token_does_not_print() {
    let credentials = Credentials::Token {
        user: "alice-the-user".into(),
        token: "ghp_secret-token".into(),
    };
    let text = format!("{credentials:?} {credentials:#?}");
    assert!(text.contains("Token"));
    assert!(!text.contains("secret-token"));
    assert!(!text.contains("alice-the-user"));
}

#[test]
fn a_key_does_not_print() {
    let credentials = Credentials::SshKey("-----BEGIN OPENSSH PRIVATE KEY-----\nsecret-key".into());
    let text = format!("{credentials:?} {credentials:#?}");
    assert!(text.contains("SshKey"));
    assert!(!text.contains("secret-key"));
    assert!(!text.contains("BEGIN"));
}
