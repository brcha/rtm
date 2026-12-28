use super::*;
use crate::fixtures::each_unset_top_level;
use rstest::rstest;
use rstest_reuse::apply;

fn parent() -> Option<ParentArg> {
    Some(ParentArg {
        number: 2,
        text: "Clean the flat".to_owned(),
    })
}

#[apply(each_unset_top_level)]
fn test_a_parent_alone_is_the_target(top_level: Option<bool>) {
    let target = move_target(parent(), top_level).unwrap().unwrap();
    assert_eq!((target.number, target.text.as_str()), (2, "Clean the flat"));
}

#[test]
fn test_top_level_alone_is_no_parent() {
    assert!(move_target(None, Some(true)).unwrap().is_none());
}

#[test]
fn test_both_are_refused() {
    let error = move_target(parent(), Some(true)).err().unwrap();
    assert_eq!(
        error,
        "Give parent or top_level, not both. Nothing was changed."
    );
}

#[apply(each_unset_top_level)]
fn test_neither_is_refused_and_never_means_the_top_level(top_level: Option<bool>) {
    let error = move_target(None, top_level).err().unwrap();
    assert_eq!(
        error,
        "Give parent, the item to move it under, or top_level: true. Nothing was changed."
    );
}
