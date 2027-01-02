use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::process::Command;

use super::*;
use crate::access::support_tests::scratch;

/// Skips itself when `ssh-keygen` is not in `PATH`, which fails the test instead when
/// `RTM_REQUIRE_SSH_KEYGEN` is set.
#[test]
fn ssh_keygen_reads_the_private_key_and_prints_the_public_one() {
    let key = SshKey::generate().unwrap();
    let dir = scratch("key");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("id");
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .unwrap()
        .write_all(key.private.as_bytes())
        .unwrap();

    let output = match Command::new("ssh-keygen")
        .args(["-y", "-f"])
        .arg(&path)
        .output()
    {
        Ok(output) => output,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            assert!(
                std::env::var_os("RTM_REQUIRE_SSH_KEYGEN").is_none(),
                "ssh-keygen is not in PATH but RTM_REQUIRE_SSH_KEYGEN is set"
            );
            return;
        }
        Err(e) => panic!("ssh-keygen: {e}"),
    };

    assert!(output.status.success(), "{output:?}");
    let printed = String::from_utf8(output.stdout).unwrap();
    // The kind and the key; the comment is the line's own.
    let fields = |line: &str| -> Vec<String> {
        line.split_whitespace().take(2).map(str::to_owned).collect()
    };
    assert_eq!(fields(&printed), fields(&key.public));
    let _ = std::fs::remove_dir_all(dir);
}
