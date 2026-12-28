//! Every text field's menu: Cut, Copy and Paste, with the field's focus and selection kept.

use super::support_tests::*;
use super::*;
use crate::fixtures::PORTRAIT;
use egui::accesskit::Role;
use egui::{Key, Modifiers, OutputCommand, PointerButton, ViewportCommand};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::{Harness, Node};
use rstest::rstest;
use rstest_reuse::{apply, template};

const ENTRIES: [&str; 3] = ["Cut", "Copy", "Paste"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Field {
    NewItem,
    Line,
    Date,
    Rename,
}

#[template]
#[rstest]
#[case::new_item(Field::NewItem)]
#[case::line(Field::Line)]
#[case::date(Field::Date)]
#[case::rename(Field::Rename)]
fn each_field(#[case] field: Field) {}

/// The app with `field` shown, holding "ab cd", and not focused (the rename field takes the focus
/// by itself).
fn showing(dir: &Path, field: Field, size: egui::Vec2) -> Harness<'static, App> {
    let mut harness = harness_in(dir, "Alpha\n", closed_url(), size, |_| {});
    let app = harness.state_mut();
    match field {
        Field::NewItem => app.new_item = "ab cd".to_owned(),
        Field::Line => open_editor(app, 0).line = "ab cd".to_owned(),
        Field::Date => open_editor(app, 0).due = "ab cd".to_owned(),
        Field::Rename => app.renaming = Some((app.files[0].path.clone(), "ab cd".to_owned())),
    }
    harness.run();
    harness
}

fn node<'h>(harness: &'h Harness<'_, App>, field: Field) -> Node<'h> {
    let name = match field {
        Field::Line => "Line",
        Field::Date => "Due Date",
        // Named by their hints, which the tree does not hold as labels. The rename field stands
        // in the tab strip, above the New item field.
        Field::NewItem | Field::Rename => {
            return (harness.query_all_by_role(Role::TextInput))
                .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
                .expect("a text field");
        }
    };
    harness.get_by_role_and_label(Role::TextInput, name)
}

fn text(harness: &Harness<'_, App>, field: Field) -> String {
    let app = harness.state();
    match field {
        Field::NewItem => app.new_item.clone(),
        Field::Line => app.editing.as_ref().unwrap().line.clone(),
        Field::Date => app.editing.as_ref().unwrap().due.clone(),
        Field::Rename => app.renaming.as_ref().expect("still renaming").1.clone(),
    }
}

/// Focuses the field with the caret before its text.
fn focus_at_start(harness: &mut Harness<'_, App>, field: Field) {
    node(harness, field).focus();
    harness.run();
    harness.key_press(Key::Home);
    harness.run();
}

fn select_first_word(harness: &mut Harness<'_, App>, field: Field) {
    focus_at_start(harness, field);
    for _ in 0..2 {
        harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
    }
    harness.run();
}

/// A right click past the end of the field's text.
fn right_click(harness: &mut Harness<'_, App>, field: Field) {
    let pos = node(harness, field).rect().right_center() - egui::vec2(3.0, 0.0);
    harness.hover_at(pos);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    harness.run();
}

fn entry<'h>(harness: &'h Harness<'_, App>, name: &'h str) -> Node<'h> {
    harness.get_by_role_and_label(Role::Button, name)
}

/// Clicks the menu's entry with the pointer and returns what the release frame asked for.
fn pick(harness: &mut Harness<'_, App>, name: &str) -> Vec<ViewportCommand> {
    entry(harness, name).click();
    harness.step();
    let commands = harness.output().viewport_output[&egui::ViewportId::ROOT]
        .commands
        .clone();
    harness.step();
    assert!(harness.query_by_label("Paste").is_none(), "the menu closed");
    commands
}

fn copied(harness: &Harness<'_, App>) -> Vec<String> {
    (harness.output().platform_output.commands.iter())
        .filter_map(|command| match command {
            OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[apply(each_field)]
fn a_right_click_opens_the_menu_with_nothing_to_cut_or_copy(field: Field) {
    let dir = temp_dir("ui-clipboard-menu");
    let mut harness = showing(&dir, field, WIDE);
    // The rename field starts with its whole text selected.
    if field == Field::Rename {
        focus_at_start(&mut harness, field);
    }

    right_click(&mut harness, field);

    for name in ENTRIES {
        let disabled = entry(&harness, name).accesskit_node().is_disabled();
        assert_eq!(disabled, name != "Paste", "{name}");
    }
    assert!(harness.query_by_label("Rename tab").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::new_item_copy(Field::NewItem, "Copy")]
#[case::new_item_cut(Field::NewItem, "Cut")]
#[case::line_copy(Field::Line, "Copy")]
#[case::line_cut(Field::Line, "Cut")]
#[case::date_copy(Field::Date, "Copy")]
#[case::date_cut(Field::Date, "Cut")]
#[case::rename_copy(Field::Rename, "Copy")]
#[case::rename_cut(Field::Rename, "Cut")]
fn the_selection_survives_the_menu_and_reaches_the_clipboard(
    #[case] field: Field,
    #[case] name: &str,
) {
    let dir = temp_dir("ui-clipboard-copy");
    let mut harness = showing(&dir, field, WIDE);
    select_first_word(&mut harness, field);

    right_click(&mut harness, field);
    let commands = pick(&mut harness, name);

    let (command, event, left) = match name {
        "Cut" => (ViewportCommand::RequestCut, egui::Event::Cut, " cd"),
        _ => (ViewportCommand::RequestCopy, egui::Event::Copy, "ab cd"),
    };
    assert!(commands.contains(&command), "{commands:?}");
    harness.event(event);
    harness.step();
    assert_eq!(copied(&harness), ["ab"]);
    assert_eq!(text(&harness, field), left);
    assert!(node(&harness, field).accesskit_node().is_focused());
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_field)]
fn paste_puts_the_text_where_the_field_was_pressed(field: Field) {
    let dir = temp_dir("ui-clipboard-paste");
    let mut harness = showing(&dir, field, WIDE);
    focus_at_start(&mut harness, field);

    right_click(&mut harness, field);
    let commands = pick(&mut harness, "Paste");

    assert!(
        commands.contains(&ViewportCommand::RequestPaste),
        "{commands:?}"
    );
    assert!(node(&harness, field).accesskit_node().is_focused());
    harness.event(egui::Event::Paste("čćšžđ".to_owned()));
    harness.run();
    assert_eq!(text(&harness, field), "ab cdčćšžđ");
    let _ = std::fs::remove_dir_all(dir);
}

/// Whether the calendar is painted: its Clear button has no accessible node.
fn calendar_shown(harness: &Harness<'_, App>) -> bool {
    (harness.output().shapes.iter()).any(|clipped| {
        matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.text() == "Clear")
    })
}

#[rstest]
#[case::unfocused(false)]
#[case::calendar_open(true)]
fn a_date_fields_menu_takes_the_calendars_place(#[case] focused: bool) {
    let dir = temp_dir("ui-clipboard-date");
    let mut harness = showing(&dir, Field::Date, WIDE);
    if focused {
        node(&harness, Field::Date).focus();
        harness.run();
        assert!(calendar_shown(&harness));
    }

    right_click(&mut harness, Field::Date);
    harness.get_by_label("Paste");
    assert!(!calendar_shown(&harness));
    pick(&mut harness, "Paste");

    harness.run();
    assert!(!egui::Popup::is_any_open(&harness.ctx));
    let _ = std::fs::remove_dir_all(dir);
}

/// Holds a finger on `field` until the menu opens, then lifts it.
fn long_press(harness: &mut Harness<'_, App>, field: Field) {
    let pos = node(harness, field).rect().center();
    let touch = |harness: &Harness<'_, App>, phase, pressed| {
        harness.event(egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(0),
            phase,
            pos,
            force: None,
        });
        harness.event(egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    };

    touch(harness, egui::TouchPhase::Start, true);
    harness.run_steps(8);
    harness.get_by_label("Paste");
    touch(harness, egui::TouchPhase::End, false);
    harness.run();
}

#[test]
fn a_long_press_opens_the_menu_and_the_keyboard_stays() {
    let dir = temp_dir("ui-clipboard-touch");
    let mut harness = showing(&dir, Field::NewItem, PORTRAIT);
    harness.state_mut().mobile = true;
    harness.run();

    long_press(&mut harness, Field::NewItem);
    pick(&mut harness, "Paste");
    harness.run();
    assert!(node(&harness, Field::NewItem).accesskit_node().is_focused());
    assert!(harness.output().platform_output.ime.is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_long_press_takes_the_focus_from_another_field() {
    let dir = temp_dir("ui-clipboard-touch-other");
    let mut harness = showing(&dir, Field::Line, PORTRAIT);
    harness.state_mut().mobile = true;
    harness.run();
    // Below the pressed field, so drawn after it.
    node(&harness, Field::Date).focus();
    harness.run();

    long_press(&mut harness, Field::Line);
    pick(&mut harness, "Paste");

    assert!(node(&harness, Field::Line).accesskit_node().is_focused());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_click_on_another_field_closes_the_menu_and_moves_there() {
    let dir = temp_dir("ui-clipboard-elsewhere");
    let mut harness = showing(&dir, Field::Date, WIDE);
    right_click(&mut harness, Field::Date);

    // Above the menu's field, so drawn before it.
    node(&harness, Field::Line).click();
    harness.run();

    assert!(harness.query_by_label("Paste").is_none());
    assert!(node(&harness, Field::Line).accesskit_node().is_focused());
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::line(Field::Line)]
#[case::date(Field::Date)]
fn a_dialog_fields_menu_lies_above_the_dialog_inside_a_narrow_window(#[case] field: Field) {
    let dir = temp_dir("ui-clipboard-dialog");
    let mut harness = showing(&dir, field, PORTRAIT);

    right_click(&mut harness, field);

    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, PORTRAIT);
    for name in ENTRIES {
        let rect = entry(&harness, name).rect();
        assert!(window.contains_rect(rect), "{name} {rect:?}");
    }
    // A click that the dialog got instead would ask for nothing.
    let commands = pick(&mut harness, "Paste");
    assert!(
        commands.contains(&ViewportCommand::RequestPaste),
        "{commands:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_field)]
fn escape_closes_the_menu_only(field: Field) {
    let dir = temp_dir("ui-clipboard-escape");
    let mut harness = showing(&dir, field, WIDE);
    select_first_word(&mut harness, field);
    right_click(&mut harness, field);

    harness.key_press(Key::Escape);
    harness.run();

    assert!(harness.query_by_label("Paste").is_none());
    // The dialog or the rename goes on, with the selection.
    assert!(node(&harness, field).accesskit_node().is_focused());
    harness.event(egui::Event::Copy);
    harness.step();
    assert_eq!(copied(&harness), ["ab"]);
    assert_eq!(text(&harness, field), "ab cd");
    let _ = std::fs::remove_dir_all(dir);
}

/// The next frame, with what the input hook adds; the harness does not call the hook.
fn hooked_frame(harness: &mut Harness<'_, App>) {
    let mut input = egui::RawInput::default();
    let ctx = harness.ctx.clone();
    eframe::App::raw_input_hook(harness.state_mut(), &ctx, &mut input);
    harness.input_mut().events.extend(input.events);
    harness.step();
}

#[rstest]
#[case::text("čćšžđ", "čćšžđ cd")]
#[case::empty("", "ab cd")]
fn a_waiting_paste_reaches_the_focused_field_once(#[case] pasted: &str, #[case] left: &str) {
    let dir = temp_dir("ui-clipboard-waiting");
    let mut harness = showing(&dir, Field::NewItem, WIDE);
    select_first_word(&mut harness, Field::NewItem);

    harness.state().pasted.set(pasted.to_owned());
    hooked_frame(&mut harness);

    assert_eq!(text(&harness, Field::NewItem), left);
    hooked_frame(&mut harness);
    assert_eq!(text(&harness, Field::NewItem), left);
    let _ = std::fs::remove_dir_all(dir);
}
