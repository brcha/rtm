//! Values that tests run over: each value is a test of its own, named after its case.
//!
//! A test takes a template with `#[apply(each_channel)]`; a name that a template uses must be in
//! scope where the template is applied.

use rstest_reuse::template;

#[template]
#[rstest]
#[case::stable(Channel::Stable)]
#[case::beta(Channel::Beta)]
fn each_channel(#[case] channel: Channel) {}
