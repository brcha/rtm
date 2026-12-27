//! Values that tests run over: each value is a test of its own, named after its case.
//!
//! A test takes a template with `#[apply(each_link_tag)]`; a constant that a template names must
//! be in scope where the template is applied.

use rstest_reuse::template;

pub(crate) const UUID_TAG: &str = "uuid:00000000-0000-0000-0000-000000000001";
pub(crate) const SUB_TAG: &str = "sub:00000000-0000-0000-0000-000000000002";
pub(crate) const BOTH_TAGS: &str =
    "uuid:00000000-0000-0000-0000-000000000001 sub:00000000-0000-0000-0000-000000000002";

#[template]
#[rstest]
#[case::uuid(UUID_TAG)]
#[case::sub(SUB_TAG)]
#[case::both(BOTH_TAGS)]
fn each_link_tag(#[case] tags: &str) {}
