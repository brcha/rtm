//! The window insets: the platform's pixels reach egui as points, and the content stays inside
//! the safe area they leave.

use super::support_tests::*;
use super::*;
use crate::fixtures::{LANDSCAPE, PORTRAIT, each_orientation};
use egui::accesskit::Role;
use egui::epaint::MarginF32;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use rstest::rstest;
use rstest_reuse::apply;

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

// Insets on all four sides, as a cutout and a navigation bar leave them in landscape.

fn inset(harness: &mut Harness<'_, App>) {
    harness.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(MarginF32 {
        top: 30.0,
        bottom: 20.0,
        left: 24.0,
        right: 16.0,
    }));
    harness.run();
}

/// `two_tabs_in` under the insets.
fn inset_app(dir: &Path, size: egui::Vec2) -> Harness<'static, App> {
    let mut harness = two_tabs_in(dir, size, false);
    inset(&mut harness);
    harness
}

fn active(harness: &Harness<'_, App>) -> PathBuf {
    harness.state().active.clone().unwrap()
}

/// Focuses the control first, so the dialog scrolls it into view, then clicks it.
fn reach(harness: &mut Harness<'_, App>, role: Role, label: &str) {
    harness.get_by_role_and_label(role, label).focus();
    harness.run();
    harness.get_by_role_and_label(role, label).click();
    harness.run();
}

fn edit_first(harness: &mut Harness<'_, App>) {
    harness.state_mut().open_editor(0);
    harness.run();
}

/// What opens a dialog or a popup, and how many of the two are then on screen.
struct Case {
    name: &'static str,
    layers: usize,
    open: fn(&mut Harness<'_, App>),
}

fn check(size: egui::Vec2, cases: &[Case]) {
    for case in cases {
        let name = case.name;
        let dir = temp_dir(&format!("ui-insets-{name}-{}", size.x));
        let mut harness = inset_app(&dir, size);
        (case.open)(&mut harness);
        harness.run();
        controls_across(&harness);
        assert_eq!(floating_inside(&harness), case.layers, "{name} at {size:?}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The dialogs and popups of both layouts.
const BOTH: &[Case] = &[
    Case {
        name: "edit",
        layers: 1,
        open: edit_first,
    },
    Case {
        name: "delete-question",
        layers: 1,
        open: |harness| {
            edit_first(harness);
            harness.state_mut().ask_delete();
        },
    },
    Case {
        name: "move-question",
        layers: 1,
        open: |harness| {
            edit_first(harness);
            let target = harness.state().move_targets().remove(0);
            harness.state_mut().ask_move(target);
        },
    },
    Case {
        name: "settings",
        layers: 1,
        open: open_settings,
    },
    Case {
        name: "archive-settings",
        layers: 1,
        open: |harness| {
            let path = active(harness);
            harness.state_mut().open_archive_settings(&path);
        },
    },
    Case {
        name: "about",
        layers: 1,
        open: |harness| harness.state_mut().about = true,
    },
    Case {
        name: "git-or-pijul",
        layers: 1,
        open: |harness| {
            let file = harness.state_mut().file_mut().unwrap();
            file.choose_vcs = Some(vec![rtmsync::Vcs::Git, rtmsync::Vcs::Pijul]);
        },
    },
    Case {
        name: "archive-question",
        layers: 1,
        open: |harness| harness.state_mut().file_mut().unwrap().archive_asking = true,
    },
    Case {
        name: "completion-question",
        layers: 1,
        open: |harness| {
            let app = harness.state_mut();
            app.add_sub_item(0, "Beta".parse().unwrap());
            app.toggle(0);
        },
    },
    Case {
        name: "close-question",
        layers: 1,
        open: |harness| {
            let path = active(harness);
            harness.state_mut().confirm_close = Some(path);
        },
    },
    Case {
        name: "files",
        layers: 1,
        open: |harness| {
            harness.state_mut().mobile = true;
            open_menu(harness);
            entry(harness, "Files…").click();
        },
    },
    Case {
        name: "remove-question",
        layers: 1,
        open: |harness| {
            let app = harness.state_mut();
            app.mobile = true;
            let files = app.files_dir();
            std::fs::create_dir_all(&files).unwrap();
            std::fs::write(files.join("old.txt"), "").unwrap();
            open_menu(harness);
            entry(harness, "Files…").click();
            harness.run();
            harness.get_by_label("Remove old.txt").click();
        },
    },
    Case {
        name: "menu",
        layers: 1,
        open: open_menu,
    },
    Case {
        name: "row-menu",
        layers: 1,
        open: |harness| {
            harness
                .get_by_role_and_label(Role::Label, "Alpha")
                .click_secondary();
        },
    },
    Case {
        name: "priority-list",
        layers: 2,
        open: |harness| {
            edit_first(harness);
            reach(harness, Role::ComboBox, "Priority");
        },
    },
    Case {
        name: "move-to",
        layers: 2,
        open: |harness| {
            edit_first(harness);
            reach(harness, Role::Button, "Move to…");
        },
    },
    Case {
        name: "calendar",
        layers: 2,
        open: |harness| {
            edit_first(harness);
            // The focus alone opens it.
            harness
                .get_by_role_and_label(Role::TextInput, "Due Date")
                .focus();
        },
    },
];

#[test]
fn every_dialog_and_popup_stays_inside_the_insets_in_portrait() {
    check(PORTRAIT, BOTH);
    check(
        PORTRAIT,
        &[
            Case {
                name: "open-files",
                layers: 1,
                open: open_chooser,
            },
            Case {
                name: "open-files-menu",
                layers: 2,
                open: |harness| {
                    open_chooser(harness);
                    harness.get_by_label("Tab menu of todo.txt").click();
                },
            },
        ],
    );
}

#[test]
fn every_dialog_and_popup_stays_inside_the_insets_in_landscape() {
    check(LANDSCAPE, BOTH);
    check(
        LANDSCAPE,
        &[
            Case {
                name: "tab-menu",
                layers: 1,
                open: |harness| support_tests::tab(harness, "todo.txt").click_secondary(),
            },
            Case {
                name: "add-tab",
                layers: 1,
                open: |harness| harness.get_by_label("Open a file").click(),
            },
        ],
    );
}

#[apply(each_orientation)]
fn the_exit_overlay_stays_inside_the_insets(size: egui::Vec2) {
    let dir = temp_dir(&format!("ui-insets-exit-{}", size.x));
    let mut harness = inset_app(&dir, size);
    harness.state_mut().exit = Some(Exit {
        held: true,
        ..Exit::new(Instant::now())
    });
    // The spinner repaints every frame.
    harness.run_steps(3);
    assert_eq!(floating_inside(&harness), 1, "{size:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_orientation)]
fn the_question_about_outside_changes_stays_inside_the_insets(size: egui::Vec2) {
    let dir = remote_and_clones(&format!("ui-insets-outside-{}", size.x), "Alpha\n");
    std::fs::write(dir.join("a/todo.txt"), "Alpha\nFrom outside\n").unwrap();
    let mut harness = synced_harness_in(&dir, size);
    settle(&mut harness);
    inset(&mut harness);
    // The dialog was open before the insets changed, and settles a frame later.
    harness.run_steps(2);
    harness.get_by_label("Commit the changes to todo.txt?");
    controls_across(&harness);
    assert_eq!(floating_inside(&harness), 1, "{size:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_sidebar_over_the_list_fills_the_room_below_the_title_bar() {
    let dir = temp_dir("ui-insets-sidebar-over");
    let mut harness = inset_app(&dir, PORTRAIT);
    harness.get_by_label("Show sidebar").click();
    harness.run();

    let panel = egui::Id::unique("sidebar-over-list");
    let rect = harness.ctx.memory(|m| m.area_rect(panel)).unwrap();
    // The title bar is 51 px high.
    assert!((rect.min.y - 81.0).abs() < 1.0, "{rect:?}");
    let bottom = harness.ctx.content_rect().bottom();
    assert!((rect.max.y - bottom).abs() < 1.0, "{rect:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// The insets of an open keyboard that leaves `room` points below the top inset.
fn keyboard(harness: &mut Harness<'_, App>, room: f32) {
    let bottom = harness.ctx.viewport_rect().height() - 30.0 - room;
    harness.input_mut().safe_area_insets = Some(safe_area(30.0, bottom));
    harness.run();
}

/// What a phone leaves above the keyboard in portrait, and in landscape.
const ROOMS: [f32; 2] = [300.0, 114.0];

/// Opens the keyboard under the focused field `field` finds, and checks that it stays in sight.
fn stays_above_the_keyboard(
    harness: &mut Harness<'_, App>,
    field: fn(&Harness<'_, App>) -> egui::Rect,
) {
    for room in ROOMS {
        keyboard(harness, room);
        let rect = field(harness);
        let content = harness.ctx.content_rect();
        assert!(content.contains_rect(rect), "{rect:?} in {content:?}");
    }
}

#[test]
fn a_focused_field_of_the_edit_dialog_stays_above_the_keyboard() {
    let dir = temp_dir("ui-insets-keyboard-edit");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), PORTRAIT, |_| {});
    edit_first(&mut harness);
    let last = |harness: &Harness<'_, App>| {
        harness
            .get_by_role_and_label(Role::TextInput, "Contexts (comma separated)")
            .rect()
    };
    harness
        .get_by_role_and_label(Role::TextInput, "Contexts (comma separated)")
        .focus();
    harness.run();

    stays_above_the_keyboard(&mut harness, last);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_focused_date_field_stays_in_sight_as_the_keyboard_takes_more_room() {
    let dir = temp_dir("ui-insets-keyboard-date");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), PORTRAIT, |_| {});
    edit_first(&mut harness);
    keyboard(&mut harness, 600.0);
    harness
        .get_by_role_and_label(Role::TextInput, "Due Date")
        .focus();
    harness.run();

    stays_above_the_keyboard(&mut harness, |harness| {
        harness
            .get_by_role_and_label(Role::TextInput, "Due Date")
            .rect()
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_focused_name_field_of_the_files_dialog_stays_above_the_keyboard() {
    let dir = temp_dir("ui-insets-keyboard-files");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), PORTRAIT, |_| {});
    harness.state_mut().mobile = true;
    open_menu(&mut harness);
    entry(&harness, "Files…").click();
    harness.run();
    harness
        .get_by_role_and_label(Role::TextInput, "File name")
        .focus();
    harness.run();

    stays_above_the_keyboard(&mut harness, |harness| {
        harness
            .get_by_role_and_label(Role::TextInput, "File name")
            .rect()
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_focused_rename_field_of_the_open_files_stays_above_the_keyboard() {
    let dir = temp_dir("ui-insets-keyboard-rename");
    let mut harness = two_tabs_in(&dir, PORTRAIT, false);
    open_chooser(&mut harness);
    pick_from_row_menu(&mut harness, "Work", "Rename tab");

    stays_above_the_keyboard(&mut harness, |harness| {
        let field = harness.get(by().role(Role::TextInput).value("Work"));
        assert!(field.is_focused());
        field.rect()
    });
    let _ = std::fs::remove_dir_all(dir);
}

/// The center of the painted `text`: the calendar's entries have no accessible name.
fn painted(harness: &Harness<'_, App>, text: &str) -> Option<egui::Pos2> {
    let mut shapes = harness.output().shapes.iter();
    shapes.find_map(|clipped| match &clipped.shape {
        egui::Shape::Text(shape) if shape.galley.text() == text => {
            Some(shape.visual_bounding_rect().center())
        }
        _ => None,
    })
}

#[test]
fn the_calendar_fits_a_low_window_and_scrolls_to_clear() {
    let dir = temp_dir("ui-insets-calendar-low");
    let size = egui::vec2(800.0, 130.0);
    let mut harness = harness_in(&dir, "Alpha due:2026-12-30\n", closed_url(), size, |_| {});
    edit_first(&mut harness);
    harness
        .get_by_role_and_label(Role::TextInput, "Due Date")
        .focus();
    harness.run();
    assert_eq!(floating_inside(&harness), 2);
    assert!(painted(&harness, "Clear").is_none_or(|pos| pos.y > size.y));

    let over = egui::pos2(painted(&harness, "December").unwrap().x, size.y / 2.0);
    harness.hover_at(over);
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -20.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
    let pos = painted(&harness, "Clear").unwrap();
    assert!(pos.y < size.y, "{pos:?}");
    harness.hover_at(pos);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    harness.run();

    let field = harness.get_by_role_and_label(Role::TextInput, "Due Date");
    assert_eq!(field.accesskit_node().value().as_deref(), Some(""));
    let _ = std::fs::remove_dir_all(dir);
}

/// The fill of the last rectangle that shows at `pos`.
fn fill_at(harness: &Harness<'_, App>, pos: egui::Pos2) -> Option<egui::Color32> {
    let mut shapes = harness.output().shapes.iter().rev();
    shapes.find_map(|clipped| match &clipped.shape {
        egui::Shape::Rect(shape) if shape.rect.intersect(clipped.clip_rect).contains(pos) => {
            Some(shape.fill)
        }
        _ => None,
    })
}

#[test]
fn the_strips_beside_the_content_take_the_colors_of_the_bars() {
    let dir = temp_dir("ui-insets-strips");
    let mut harness = harness_in(&dir, "Alpha\n", closed_url(), LANDSCAPE, |config| {
        config.theme = "light".into();
    });
    inset(&mut harness);
    let p = &theme::LIGHT;
    let strips = |harness: &Harness<'_, App>| {
        // Left and right of the title bar, then of the page.
        [(12.0, 55.0), (792.0, 55.0), (12.0, 200.0), (792.0, 200.0)]
            .map(|(x, y)| fill_at(harness, egui::pos2(x, y)).unwrap())
    };
    assert_eq!(strips(&harness), [p.header, p.header, p.panel, p.bg]);

    // The title bar's line reaches into both side strips.
    assert!(harness.output().shapes.iter().any(|clipped| matches!(
        clipped.shape,
        egui::Shape::LineSegment { points: [from, to], .. }
            if from.y == to.y && from.y < 100.0 && from.x <= 12.0 && to.x >= 792.0
                && clipped.clip_rect.x_range().contains(12.0)
                && clipped.clip_rect.x_range().contains(792.0)
    )));

    // A dialog shades the strips, and they clear when it closes.
    harness.state_mut().about = true;
    harness.run();
    assert_eq!(strips(&harness), [theme::BACKDROP; 4]);
    harness.state_mut().about = false;
    harness.run();
    assert_eq!(strips(&harness), [p.header, p.header, p.panel, p.bg]);

    harness.get_by_label("Hide sidebar").click();
    harness.run();
    assert_eq!(strips(&harness), [p.header, p.header, p.bg, p.bg]);
    let _ = std::fs::remove_dir_all(dir);
}

/// egui asks for a keyboard only while the focused field is in view, and a phone's keyboard takes
/// that view. In landscape the request would lapse, and the keyboard close and open without end.
#[test]
fn a_field_the_keyboard_hides_keeps_the_keyboard() {
    let dir = temp_dir("ui-insets-keyboard-hidden");
    let mut harness = harness_in(
        &dir,
        "Alpha\n",
        closed_url(),
        egui::vec2(792.0, 363.0),
        |_| {},
    );
    // No insets before the keyboard, as in a floating window.
    edit_first(&mut harness);
    harness
        .get_by_role_and_label(Role::TextInput, "Contexts (comma separated)")
        .focus();
    harness.run();

    harness.input_mut().safe_area_insets = Some(safe_area(30.0, 363.0 - 30.0 - 114.0));
    for frame in 0..10 {
        harness.step();
        assert!(
            harness.output().platform_output.ime.is_some(),
            "frame {frame}"
        );
    }
    let field = harness.get_by_role_and_label(Role::TextInput, "Contexts (comma separated)");
    assert!(harness.ctx.content_rect().contains_rect(field.rect()));

    // A dialog that goes takes the request with it. Not Escape, which drops the focus itself.
    harness.state_mut().editing = None;
    harness.run();
    assert!(harness.output().platform_output.ime.is_none());
    let _ = std::fs::remove_dir_all(dir);
}
