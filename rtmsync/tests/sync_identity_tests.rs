#![cfg(feature = "linked")]

use std::path::Path;
use std::process::Command;

use rtmsync::{Change, Error, Identity, Vcs};

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn identity(name: &str, email: &str) -> Identity {
    Identity {
        name: name.into(),
        email: email.into(),
    }
}

/// Appends a line to the clone's todo file, commits it and returns the commit's author.
fn author_of_a_commit(clone: &Path, line: &str) -> String {
    let file = clone.join("todo.txt");
    let mut text = std::fs::read_to_string(&file).unwrap_or_default();
    text.push_str(line);
    text.push('\n');
    std::fs::write(&file, text).unwrap();
    Vcs::Git
        .commit(&file, &Change::Add(line.parse().unwrap()))
        .unwrap();
    git(clone, &["log", "-1", "--format=%an <%ae>"])
}

// The only test of this file: it sets process-wide state.
#[test]
fn the_default_identity_comes_from_the_configuration_directory_alone() {
    let dir = std::env::temp_dir().join(format!("rtmsync identity test {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (user, xdg, home) = (dir.join("user"), dir.join("xdg"), dir.join("home"));
    for directory in [&user, &xdg.join("git"), &home] {
        std::fs::create_dir_all(directory).unwrap();
    }
    // Configurations that libgit2 would read if it looked anywhere but the directory given.
    let decoy = "[user]\n\tname = Decoy\n\temail = decoy@example.com\n";
    std::fs::write(user.join(".gitconfig"), decoy).unwrap();
    std::fs::write(xdg.join("git/config"), decoy).unwrap();
    // SAFETY: no other thread of this process reads the environment.
    unsafe {
        std::env::set_var("HOME", &user);
        std::env::set_var("XDG_CONFIG_HOME", &xdg);
    }
    let default = identity("Default User", "default@example.com");

    let refused = rtmsync::set_default_identity(&default);
    assert!(matches!(refused, Err(Error::Failed(_))), "{refused:?}");

    rtmsync::set_config_home(&home).unwrap();
    rtmsync::set_config_home(&home).unwrap();
    assert!(rtmsync::set_config_home(&user).is_err());
    assert_eq!(rtmsync::default_identity().unwrap(), None);

    git(&dir, &["init", "--quiet", "--bare", "remote"]);
    let remote = dir.join("remote");
    let remote = remote.to_str().unwrap();
    let shared = dir.join("shared");
    let refused = rtmsync::clone(remote, &shared, None);
    assert!(matches!(refused, Err(Error::Failed(_))), "{refused:?}");
    assert!(!shared.exists());

    assert!(rtmsync::set_default_identity(&identity("", "a@example.com")).is_err());
    assert!(!home.join(".gitconfig").exists());
    // As a stopped app would leave it.
    std::fs::write(home.join(".gitconfig.lock"), "").unwrap();
    rtmsync::set_default_identity(&default).unwrap();
    assert_eq!(rtmsync::default_identity().unwrap(), Some(default));

    rtmsync::clone(remote, &shared, None).unwrap();
    let local = std::fs::read_to_string(shared.join(".git/config")).unwrap();
    assert!(!local.contains("[user]"), "{local}");
    assert_eq!(
        author_of_a_commit(&shared, "one"),
        "Default User <default@example.com>"
    );

    let own = dir.join("own");
    let other = identity("Own User", "own@example.com");
    rtmsync::clone(remote, &own, Some(&other)).unwrap();
    assert_eq!(git(&own, &["config", "--local", "user.name"]), "Own User");
    assert_eq!(
        author_of_a_commit(&own, "two"),
        "Own User <own@example.com>"
    );

    rtmsync::set_default_identity(&identity("New Default", "new@example.com")).unwrap();
    assert_eq!(
        author_of_a_commit(&shared, "three"),
        "New Default <new@example.com>"
    );
    assert_eq!(
        author_of_a_commit(&own, "four"),
        "Own User <own@example.com>"
    );
}
