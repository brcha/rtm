//! The rules for a repository's name and what the setup form asks the clone for.

use rstest::rstest;

use super::*;

#[rstest]
#[case("work", Ok("work"))]
#[case("  work todo  ", Ok("work todo"))]
#[case("", Err("Enter a name for the repository."))]
#[case("   ", Err("Enter a name for the repository."))]
#[case("a/b", Err("A repository name cannot contain / or \\."))]
#[case("a\\b", Err("A repository name cannot contain / or \\."))]
#[case(".work", Err("A repository name cannot start with a dot."))]
#[case("..", Err("A repository name cannot start with a dot."))]
#[case(" taken ", Err("There is a repository of that name already."))]
fn a_typed_name(#[case] typed: &str, #[case] expected: Result<&str, &str>) {
    let name = new_name(typed, &["taken"]);
    assert_eq!(name.as_deref().map_err(String::as_str), expected);
}

#[rstest]
#[case("https://example.com/you/todo.git", "todo")]
#[case("https://example.com/you/todo", "todo")]
#[case("https://example.com/you/todo.git/", "todo")]
#[case("ssh://git@example.com:22/you/todo.git", "todo")]
#[case("git@example.com:you/todo.git", "todo")]
#[case("git@example.com:todo", "todo")]
#[case("  /srv/git/todo.git  ", "todo")]
#[case("https://example.com/you/.git", "")]
#[case("", "")]
fn the_name_an_address_suggests(#[case] address: &str, #[case] expected: &str) {
    assert_eq!(name_from(address), expected);
}

/// The names of the default the clone writes and of the identity written into it.
fn identities(task: Task) -> (Option<String>, Option<String>) {
    match task {
        Task::Clone {
            make_default,
            identity,
            ..
        } => (make_default.map(|i| i.name), identity.map(|i| i.name)),
        Task::ReadIdentity | Task::WriteIdentity(_) => panic!("not a clone"),
    }
}

#[rstest]
#[case::the_default(true, false, true, (None, None))]
#[case::another_than_the_default(true, true, true, (None, Some("Ann")))]
#[case::the_first_one_the_app_keeps(false, false, true, (Some("Ann"), None))]
#[case::no_default_to_keep(false, false, false, (None, Some("Ann")))]
#[case::the_users_default(true, false, false, (None, None))]
fn the_identity_a_clone_gets(
    #[case] has_default: bool,
    #[case] other_identity: bool,
    #[case] own_identity: bool,
    #[case] expected: (Option<&str>, Option<&str>),
) {
    let form = SetupForm {
        address: " https://example.com/todo.git ".to_owned(),
        name: "todo".to_owned(),
        other_identity,
        identity_name: " Ann ".to_owned(),
        identity_email: "ann@example.com".to_owned(),
        ..SetupForm::default()
    };
    let task = form
        .task(Path::new("repos"), &[], has_default, own_identity)
        .unwrap();
    if let Task::Clone { url, dir, .. } = &task {
        assert_eq!(url, "https://example.com/todo.git");
        assert_eq!(dir, &Path::new("repos").join("todo"));
    }
    let (make_default, identity) = identities(task);
    assert_eq!((make_default.as_deref(), identity.as_deref()), expected);
}

#[rstest]
#[case::no_address("", "todo", "Ann", "a@b", "Enter the repository's address.")]
#[case::no_name("x", "", "Ann", "a@b", "Enter a name for the repository.")]
#[case::no_commit_name("x", "todo", " ", "a@b", "Enter a name and an email for the commits.")]
#[case::no_commit_email("x", "todo", "Ann", "", "Enter a name and an email for the commits.")]
fn a_form_that_cannot_clone(
    #[case] address: &str,
    #[case] name: &str,
    #[case] identity_name: &str,
    #[case] identity_email: &str,
    #[case] error: &str,
) {
    let form = SetupForm {
        address: address.to_owned(),
        name: name.to_owned(),
        identity_name: identity_name.to_owned(),
        identity_email: identity_email.to_owned(),
        ..SetupForm::default()
    };
    let refused = form.task(Path::new("repos"), &[], false, true).err();
    assert_eq!(refused.as_deref(), Some(error));
}

#[test]
fn a_listed_repository_keeps_its_name_when_set_up_again() {
    let mut form = SetupForm::again("todo".to_owned(), "x".to_owned());
    form.identity_name = "Ann".to_owned();
    form.identity_email = "a@b".to_owned();
    assert!(
        form.task(Path::new("repos"), &["todo"], false, true)
            .is_ok()
    );
}
