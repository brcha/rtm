#![cfg(feature = "linked")]

use rtmsync::{Checked, Error, Vcs, check};

#[test]
fn pijul_is_unavailable() {
    let dir = std::env::temp_dir().join(format!("rtmsync linked test {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".pijul")).unwrap();
    let todo = dir.join("todo.txt");
    std::fs::write(&todo, "").unwrap();

    let error = Vcs::Pijul.state(&todo).unwrap_err();
    assert!(matches!(error, Error::Unavailable(_)), "{error:?}");
    assert_eq!(error.to_string(), "Pijul is not supported on this platform");
    let result = check(&todo, None, false);
    assert!(
        matches!(result, Ok(Checked::Unavailable(Error::Unavailable(_)))),
        "{result:?}"
    );
}
