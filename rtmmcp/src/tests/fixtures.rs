//! Values that tests run over: each value is a test of its own, named after its case.
//!
//! A test takes a template with `#[apply(each_link_tag)]`; a constant that a template names must
//! be in scope where the template is applied.

use rstest_reuse::template;

pub(crate) const UUID: &str = "uuid:6f3c8f0e-2b1a-4c5d-9e8f-7a6b5c4d3e2f";
pub(crate) const SUB: &str = "sub:1a2b3c4d-5e6f-4a1b-8c2d-3e4f5a6b7c8d";

#[template]
#[rstest]
#[case::uuid(UUID)]
#[case::sub(SUB)]
fn each_link_tag(#[case] tag: &str) {}

#[template]
#[rstest]
#[case::absent(None)]
#[case::off(Some(false))]
fn each_unset_top_level(#[case] top_level: Option<bool>) {}
