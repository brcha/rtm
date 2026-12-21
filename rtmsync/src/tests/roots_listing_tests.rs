use std::path::PathBuf;

use super::*;

const BLOCK: &str = "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n";

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rtmsync roots {} {name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_block_is_taken_from_a_file_with_text_after_it() {
    let dir = scratch("text after");
    std::fs::write(
        dir.join("a1b2c3d4.0"),
        format!("{BLOCK}Certificate:\n    Data:\n        Version: 3 (0x2)\n"),
    )
    .unwrap();
    assert_eq!(pem_blocks(&[&dir]), [BLOCK]);
}

#[test]
fn a_file_without_a_block_is_skipped() {
    let dir = scratch("no block");
    std::fs::write(dir.join("notes.txt"), "not a certificate\n").unwrap();
    std::fs::write(dir.join("a1b2c3d4.0"), BLOCK).unwrap();
    assert_eq!(pem_blocks(&[&dir]), [BLOCK]);
}

#[test]
fn a_missing_first_directory_falls_back_to_the_second() {
    let dir = scratch("fallback");
    let missing = dir.join("missing");
    let second = dir.join("second");
    std::fs::create_dir(&second).unwrap();
    std::fs::write(second.join("a1b2c3d4.0"), BLOCK).unwrap();
    assert_eq!(pem_blocks(&[&missing, &second]), [BLOCK]);
}

#[test]
fn the_first_directory_with_a_block_wins() {
    let dir = scratch("first wins");
    let (first, second) = (dir.join("first"), dir.join("second"));
    std::fs::create_dir(&first).unwrap();
    std::fs::create_dir(&second).unwrap();
    std::fs::write(first.join("a.0"), BLOCK).unwrap();
    std::fs::write(
        second.join("b.0"),
        "-----BEGIN CERTIFICATE-----\nOTHER\n-----END CERTIFICATE-----\n",
    )
    .unwrap();
    assert_eq!(pem_blocks(&[&first, &second]), [BLOCK]);
}
