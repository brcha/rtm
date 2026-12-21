//! The window insets: the platform's pixels reach egui as points, and the content stays inside
//! the safe area they leave.

use super::support_tests::*;
use super::*;
use egui::epaint::MarginF32;
use egui_kittest::kittest::Queryable;

fn safe_area(top: f32, bottom: f32) -> egui::SafeAreaInsets {
    egui::SafeAreaInsets(MarginF32 {
        top,
        bottom,
        ..MarginF32::ZERO
    })
}

/// What the hook leaves in the input of a window with two pixels per point.
fn hooked(app: &mut App) -> Option<egui::SafeAreaInsets> {
    let mut input = egui::RawInput::default();
    input
        .viewports
        .entry(input.viewport_id)
        .or_default()
        .native_pixels_per_point = Some(2.0);
    eframe::App::raw_input_hook(app, &app.ctx.clone(), &mut input);
    input.safe_area_insets
}

#[test]
fn reported_pixels_become_points_and_zeros_are_passed_on() {
    let dir = temp_dir("ui-insets-hook");
    let mut app = bare_app(&dir, None);

    assert_eq!(hooked(&mut app), None);

    app.insets.set(0, 96, 0, 48);
    assert_eq!(hooked(&mut app), Some(safe_area(48.0, 24.0)));

    // egui keeps the last safe area, so a return to zero has to be passed on.
    app.insets.set(0, 0, 0, 0);
    assert_eq!(hooked(&mut app), Some(safe_area(0.0, 0.0)));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_menu_lies_below_the_top_inset_in_a_narrow_window() {
    let dir = temp_dir("ui-insets-top");
    let mut harness = harness_in(
        &dir,
        "Alpha\n",
        closed_url(),
        egui::vec2(360.0, 650.0),
        |_| {},
    );
    harness.input_mut().safe_area_insets = Some(safe_area(30.0, 20.0));
    harness.run();

    assert!(harness.get_by_label("Menu").rect().min.y >= 30.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_sidebar_ends_above_the_bottom_inset() {
    let dir = temp_dir("ui-insets-bottom");
    let mut harness = harness(&dir, "Alpha\n", |_| {});
    let height = harness.ctx.viewport_rect().height();
    harness.input_mut().safe_area_insets = Some(safe_area(30.0, 20.0));
    harness.run();

    assert!(harness.get_by_label("Total items: 1").rect().max.y <= height - 20.0);
    let _ = std::fs::remove_dir_all(dir);
}
