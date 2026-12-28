//! Values that tests run over: each value is a test of its own, named after its case.
//!
//! A test takes a template with `#[apply(each_interface)]`; a constant that a template names must
//! be in scope where the template is applied.

use eframe::egui;
use rstest_reuse::template;

/// A phone held upright, and on its side.
pub(crate) const PORTRAIT: egui::Vec2 = egui::vec2(360.0, 650.0);
pub(crate) const LANDSCAPE: egui::Vec2 = egui::vec2(800.0, 330.0);

#[template]
#[rstest]
#[case::desktop(false)]
#[case::phone(true)]
fn each_interface(#[case] mobile: bool) {}

#[template]
#[rstest]
#[case::portrait(PORTRAIT)]
#[case::landscape(LANDSCAPE)]
fn each_orientation(#[case] size: egui::Vec2) {}

#[template]
#[rstest]
#[case::button(false)]
#[case::escape(true)]
fn each_way_to_close(#[case] escape: bool) {}

/// What a phone leaves above the keyboard in portrait, and in landscape.
#[template]
#[rstest]
#[case::portrait(300.0)]
#[case::landscape(114.0)]
fn each_keyboard_room(#[case] room: f32) {}
