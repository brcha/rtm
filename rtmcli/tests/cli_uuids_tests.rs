//! `uuid:` and `sub:` tags in rtmcli, on scratch files outside any repository.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TYPED: [&str; 2] = [
    "Buy bread uuid:00000000-0000-0000-0000-000000000001",
    "Buy bread sub:00000000-0000-0000-0000-000000000001",
];

const REFUSAL: &str = "Error: uuid: and sub: tags are set by linking items and cannot be typed";

/// Runs rtmcli on `file` with `args`, with settings from the environment cleared.
fn rtmcli(file: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rtmcli"))
        .arg("-f")
        .arg(file)
        .args(args)
        .env_remove("TODOTXT")
        .env_remove("RTM_NO_SYNC")
        .env_remove("RTM_VCS")
        .env_remove("RTM_UPDATE_URL")
        .env_remove("RTM_ARCHIVE_DAYS")
        .output()
        .unwrap()
}

/// The `todo.txt` of a fresh scratch directory, not yet created.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rtmcli uuids test {} {name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("todo.txt")
}

fn assert_refused(output: &Output) {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(REFUSAL), "{stderr}");
}

#[test]
fn add_refuses_a_typed_link_tag() {
    let file = scratch("typed tag");
    std::fs::write(&file, "Buy milk\n").unwrap();
    for line in TYPED {
        assert_refused(&rtmcli(&file, &["add", line]));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Buy milk\n");
    }
}

#[test]
fn add_refusing_a_typed_link_tag_creates_no_file() {
    let file = scratch("typed tag, no file");
    for line in TYPED {
        assert_refused(&rtmcli(&file, &["add", line]));
        assert!(!file.exists());
    }
}
