use super::*;

/// A library of the lines as loaded: `add_item` would stamp creation dates on them.
pub(super) fn library(lines: &[impl AsRef<str>]) -> TodoLibrary {
    let mut lib = TodoLibrary::new("dummy.txt".to_string());
    lib.items
        .extend(lines.iter().map(|line| line.as_ref().parse().unwrap()));
    lib
}

pub(super) fn lines(lib: &TodoLibrary) -> Vec<String> {
    lib.items.iter().map(ToString::to_string).collect()
}

pub(super) fn project(name: &str) -> TodoProject {
    TodoProject {
        name: name.to_string(),
    }
}

pub(super) fn context(name: &str) -> TodoContext {
    TodoContext {
        name: name.to_string(),
    }
}
