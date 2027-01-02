//! Where the phone interface is on, every control is large enough for a finger and no two share
//! an area; where it is off, the desktop's sizes stay.

use super::support_tests::*;
use super::*;
use crate::fixtures::{LANDSCAPE, PORTRAIT, each_interface, each_orientation};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rstest::rstest;
use rstest_reuse::apply;

const TODO: &str = "(A) Parent +work +a @home due:2026-01-01 uuid:00000000-0000-0000-0000-000000000001\n\
                    Child sub:00000000-0000-0000-0000-000000000001\n\
                    x Done rec:1w\n";

const CONTROLS: [Role; 9] = [
    Role::Button,
    Role::CheckBox,
    Role::RadioButton,
    Role::Tab,
    Role::ComboBox,
    Role::SpinButton,
    Role::TextInput,
    Role::MultilineTextInput,
    Role::Link,
];

fn app_on(dir: &Path, size: egui::Vec2, mobile: bool) -> Harness<'static, App> {
    let mut harness = harness_in(dir, TODO, closed_url(), size, |_| {});
    harness.state_mut().mobile = mobile;
    harness.run();
    harness
}

/// The name, role and rectangle of every control of the topmost layer that shows one.
fn controls(harness: &Harness<'_, App>) -> Vec<(String, egui::Rect)> {
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, harness.ctx.content_rect().size());
    CONTROLS
        .iter()
        .flat_map(|&role| harness.query_all_by_role(role).collect::<Vec<_>>())
        .filter(|node| node.accesskit_node().bounding_box().is_some())
        .map(|node| {
            let name = format!(
                "{:?} {:?}",
                node.accesskit_node().role(),
                node.accesskit_node().label()
            );
            (name, node.rect())
        })
        // What a scroll area or the window cuts off is reached by scrolling.
        .filter(|(_, rect)| window.expand(0.5).contains_rect(*rect))
        .collect()
}

/// Every control in sight is at least 44 px each way, and no two overlap, a control that lies
/// inside another (a tab's close button) aside. `behind` are the names of the controls a dialog or
/// popup covers.
fn check(harness: &Harness<'_, App>, screen: &str, behind: &[String]) {
    let shown: Vec<_> = (controls(harness).into_iter())
        .filter(|(name, _)| !behind.contains(name))
        .collect();
    assert!(!shown.is_empty(), "{screen}: no control");
    for (name, rect) in &shown {
        assert!(
            rect.width() >= theme::TOUCH - 0.5 && rect.height() >= theme::TOUCH - 0.5,
            "{screen}: {name} is {:?}",
            rect.size()
        );
    }
    for (i, (a, first)) in shown.iter().enumerate() {
        for (b, second) in &shown[i + 1..] {
            let nested = first.expand(0.5).contains_rect(*second)
                || second.expand(0.5).contains_rect(*first);
            let common = first.intersect(*second);
            assert!(
                nested || common.width() <= 0.5 || common.height() <= 0.5,
                "{screen}: {a} {first:?} overlaps {b} {second:?}"
            );
        }
    }
}

fn names(harness: &Harness<'_, App>) -> Vec<String> {
    controls(harness)
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

/// Checks the screen `open` brings up over the page.
fn over_page(dir: &Path, size: egui::Vec2, screen: &str, open: impl FnOnce(&mut Harness<'_, App>)) {
    let mut harness = app_on(dir, size, true);
    let behind = names(&harness);
    open(&mut harness);
    harness.run();
    check(&harness, &format!("{screen} at {size:?}"), &behind);
}

#[apply(each_orientation)]
fn the_page_and_the_title_bar_are_large_enough_for_a_finger(size: egui::Vec2) {
    let dir = temp_dir("ui-touch-page");
    let harness = app_on(&dir, size, true);
    check(&harness, &format!("page at {size:?}"), &[]);
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_orientation)]
fn menus_and_lists_are_large_enough_for_a_finger(size: egui::Vec2) {
    let dir = temp_dir("ui-touch-menus");
    over_page(&dir, size, "menu", |h| h.get_by_label("Menu").click());
    over_page(&dir, size, "field menu", |h| {
        h.get_by_role(Role::TextInput).click_secondary()
    });
    over_page(&dir, size, "row menu", |h| {
        let mut texts = h.query_all_by_label_contains("Parent");
        let row = texts.find(|n| n.accesskit_node().role() == Role::Label);
        row.unwrap().click_secondary()
    });
    if size.x < NARROW_WIDTH {
        over_page(&dir, size, "sidebar", |h| {
            h.get_by_label("Show sidebar").click()
        });
        over_page(&dir, size, "open files", |h| {
            h.get_by_label("Open files: 1").click()
        });
        // Over the list of open files, which the menu covers in turn.
        let mut harness = app_on(&dir, size, true);
        harness.get_by_label("Open files: 1").click();
        harness.run();
        let behind = names(&harness);
        harness.get_by_label("Tab menu of todo.txt").click();
        harness.run();
        check(&harness, &format!("tab menu at {size:?}"), &behind);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_orientation)]
fn dialogs_are_large_enough_for_a_finger(size: egui::Vec2) {
    let dir = temp_dir("ui-touch-dialogs");
    over_page(&dir, size, "editor", |h| {
        open_editor(h.state_mut(), 0);
    });
    over_page(&dir, size, "delete question", |h| {
        open_editor(h.state_mut(), 0);
        h.state_mut().ask_delete();
    });
    over_page(&dir, size, "settings", |h| {
        let mut form = SettingsForm::new(&h.state().config);
        form.identity = Some(rtmsync::Identity {
            name: "Ann".to_owned(),
            email: "ann@example.com".to_owned(),
        });
        h.state_mut().settings = Some(form);
    });
    over_page(&dir, size, "archive settings", |h| {
        let path = h.state().files[0].path.clone();
        h.state_mut().open_archive_settings(&path)
    });
    over_page(&dir, size, "about", |h| h.state_mut().about = true);
    over_page(&dir, size, "files", |h| {
        let listed = h.state().files_dir();
        std::fs::create_dir_all(&listed).unwrap();
        std::fs::write(listed.join("listed.txt"), "").unwrap();
        let clone = h.state().repos_dir().join("work");
        std::fs::create_dir_all(&clone).unwrap();
        std::fs::write(clone.join("cloned.txt"), "").unwrap();
        h.state_mut().config.repos = ["work", "gone"]
            .map(|name| crate::config::RepoEntry {
                name: name.to_owned(),
                url: format!("https://example.com/{name}.git"),
            })
            .to_vec();
        h.state_mut().identity = Some(None);
        h.state_mut().file_list = Some(FilesForm::default());
        h.state_mut().read_files();
    });
    over_page(&dir, size, "repository removal question", |h| {
        h.state_mut().file_list = Some(FilesForm {
            removing: Some(crate::files::Removal::Repository {
                name: "work".to_owned(),
                url: "https://example.com/work.git".to_owned(),
                unpushed: Some(Ok(true)),
            }),
            ..Default::default()
        });
    });
    for screen in [
        "setup form with the key",
        "access",
        "setup form with a token",
        "access to a token",
    ] {
        let https = screen.ends_with("token");
        over_page(&dir, size, screen, |h| {
            let creds = h.state().config_path.with_file_name("creds");
            let phone = crate::access::support_tests::Phone::default();
            // Made by the first screen; `over_page` keeps the directory.
            let access = phone.lock(&creds);
            access.prepare();
            access.poll();
            let address = |name: &str| {
                if https {
                    format!("https://example.com/{name}.git")
                } else {
                    format!("git@example.com:{name}.git")
                }
            };
            if screen == "access to a token" {
                // With a token saved, "Remove token" shows too.
                access.open(false).unwrap();
                access.poll();
                let token = crate::creds::Token {
                    url: address("work"),
                    user: String::new(),
                    secret: crate::creds::Secret("s3cret".to_owned()),
                };
                access.save_token("work", token).unwrap();
            }
            let key = rtmsync::HostKey {
                host: "example.com".to_owned(),
                fingerprint: "SHA256:abc".to_owned(),
            };
            let app = h.state_mut();
            app.access = Some(access);
            app.identity = Some(None);
            app.config.repos = vec![crate::config::RepoEntry {
                name: "work".to_owned(),
                url: address("work"),
            }];
            app.host_keys.insert("work".to_owned(), key.clone());
            app.file_list = Some(FilesForm::default());
            app.read_files();
            if screen.starts_with("access") {
                app.file_list.as_mut().unwrap().access = Some("work".to_owned());
            } else {
                app.setup = Some(crate::repos::SetupForm {
                    address: address("new"),
                    host_key: (!https).then_some(key),
                    ..Default::default()
                });
            }
        });
    }
    over_page(&dir, size, "setup form", |h| {
        h.state_mut().identity = Some(Some(rtmsync::Identity {
            name: "Ann".to_owned(),
            email: "ann@example.com".to_owned(),
        }));
        h.state_mut().file_list = Some(FilesForm::default());
        h.state_mut().setup = Some(crate::repos::SetupForm {
            other_identity: true,
            ..Default::default()
        });
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_orientation)]
fn the_questions_and_the_move_are_large_enough_for_a_finger(size: egui::Vec2) {
    let dir = temp_dir("ui-touch-questions");
    let mut harness = two_tabs_in(&dir, size, false);
    harness.state_mut().mobile = true;
    harness.run();
    let behind = names(&harness);
    harness.state_mut().confirm_close = Some(harness.state().files[0].path.clone());
    harness.run();
    check(&harness, &format!("close question at {size:?}"), &behind);
    harness.state_mut().confirm_close = None;

    open_editor(harness.state_mut(), 0);
    harness.run();
    harness.get_by_label("Move to…").scroll_to_me();
    harness.run();
    // Scrolled first, so that what is in sight is what the list covers.
    let behind = names(&harness);
    harness.get_by_label("Move to…").click();
    harness.run();
    check(&harness, &format!("Move to at {size:?}"), &behind);

    // The question about removing a listed file.
    let listed = harness.state().files_dir();
    std::fs::create_dir_all(&listed).unwrap();
    std::fs::write(listed.join("listed.txt"), "").unwrap();
    harness.state_mut().editing = None;
    harness.state_mut().file_list = Some(FilesForm::default());
    harness.state_mut().read_files();
    harness.run();
    let behind = names(&harness);
    harness.get_by_label("Remove listed.txt").click();
    harness.run();
    check(&harness, &format!("remove question at {size:?}"), &behind);

    harness.state_mut().file_list = None;
    close_by_conflict(harness.state_mut(), rtmsync::Vcs::Git);
    harness.run();
    check(&harness, &format!("closed by a conflict at {size:?}"), &[]);
    let behind = names(&harness);
    harness.get_by_label("Discard local changes…").click();
    harness.run();
    check(&harness, &format!("discard question at {size:?}"), &behind);
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_orientation)]
fn the_title_bar_with_a_sync_status_is_large_enough_for_a_finger(size: egui::Vec2) {
    let dir = remote_and_clones("ui-touch-sync", "Alpha\n");
    let mut harness = synced_harness_in(&dir, size);
    settle(&mut harness);
    harness.state_mut().mobile = true;
    harness.step();
    settle(&mut harness);
    check(&harness, &format!("synced page at {size:?}"), &[]);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(feature = "update-check")]
#[apply(each_orientation)]
fn the_update_notice_is_large_enough_for_a_finger(size: egui::Vec2) {
    let dir = temp_dir("ui-touch-notice");
    let (url, server) = serve_release("999.0.0");
    let mut harness = harness_in(&dir, TODO, url, size, |config| {
        config.check_for_updates = true;
    });
    harness.state_mut().mobile = true;
    harness.state_mut().updates.set(true, Instant::now());
    wait_for_notice(&mut harness);
    server.join().unwrap();
    harness.run();
    check(&harness, &format!("update notice at {size:?}"), &[]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_start_page_is_large_enough_for_a_finger() {
    let dir = temp_dir("ui-touch-start");
    let mut harness = app_on(&dir, PORTRAIT, true);
    harness.state_mut().files.clear();
    harness.state_mut().active = None;
    harness.run();
    check(&harness, "start page", &[]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_calendar_grows_for_a_finger() {
    let dir = temp_dir("ui-touch-calendar");
    let mut harness = app_on(&dir, PORTRAIT, true);
    open_editor(harness.state_mut(), 0);
    harness.run();
    harness.get_by_label("Due Date").click();
    harness.run();
    let layers: Vec<_> = harness
        .ctx
        .memory(|m| m.areas().visible_layer_ids().into_iter().collect());
    let grown = layers.iter().any(|layer| {
        harness
            .ctx
            .memory(|m| m.area_rect(layer.id))
            // Header 44, weekdays 28, six weeks of 44 and Clear 44, seven columns of 44.
            .is_some_and(|r| r.width() >= 308.0 && r.width() < 320.0 && r.height() >= 380.0)
    });
    assert!(grown);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_title_bar_keeps_its_height_and_a_tab_shows_its_cross_without_a_pointer() {
    let dir = temp_dir("ui-touch-bar");
    let harness = app_on(&dir, LANDSCAPE, true);
    // The menu button stands in the middle of the 50 px bar.
    let menu = harness.get_by_label("Menu").rect();
    assert_eq!((menu.min.y, menu.max.y), (3.0, 47.0), "{menu:?}");
    let close = harness.get_by_label("Close todo.txt").rect();
    assert_eq!(close.size(), egui::Vec2::splat(theme::TOUCH), "{close:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[apply(each_interface)]
fn a_click_on_the_blank_part_of_a_row_opens_the_editor_for_a_finger_only(mobile: bool) {
    let dir = temp_dir("ui-touch-blank");
    let mut harness = app_on(&dir, PORTRAIT, mobile);
    let text = harness.get_by_role_and_label(Role::Label, "Child").rect();
    let blank = egui::pos2(PORTRAIT.x - 30.0, text.center().y);
    harness.drag_at(blank);
    harness.drop_at(blank);
    harness.run();
    assert_eq!(harness.state().editing.is_some(), mobile);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_phones_page_keeps_its_margins_slim() {
    let dir = temp_dir("ui-touch-margins");
    let harness = app_on(&dir, PORTRAIT, true);
    // The add row's field starts where the list does.
    let field = harness.get_by_role(Role::TextInput).rect();
    assert!(field.min.x <= 14.0, "{field:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_desktop_sizes_stay() {
    let dir = temp_dir("ui-touch-desktop");
    let harness = app_on(&dir, LANDSCAPE, false);
    let menu = harness.get_by_label("Menu").rect();
    assert_eq!(menu.height(), 26.0, "{menu:?}");
    let shown = harness.get_by_role_and_label(Role::Tab, "todo.txt").rect();
    assert_eq!(shown.height(), 32.0, "{shown:?}");
    let field = harness.get_by_role(Role::TextInput).rect();
    assert_eq!(field.height(), 38.0, "{field:?}");
    // The rows' checkboxes, right of the sidebar's view settings.
    let mut boxes: Vec<_> = (harness.query_all_by_role(Role::CheckBox))
        .map(|node| node.rect())
        .filter(|rect| rect.min.x > 220.0)
        .collect();
    boxes.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
    assert!(boxes.len() >= 2, "{boxes:?}");
    assert_eq!(boxes[1].min.y - boxes[0].min.y, 45.0, "{boxes:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_docked_sidebar_scrolls_to_its_tags_above_the_total_in_landscape() {
    let dir = temp_dir("ui-touch-sidebar");
    let mut harness = app_on(&dir, LANDSCAPE, true);
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, LANDSCAPE);
    let total = harness.get_by_label("Total items: 3").rect();
    assert!(window.contains_rect(total), "{total:?}");

    harness.hover_at(harness.get_by_label("Show completed items").rect().center());
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -1000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
    let tag = harness.get_by_role_and_label(Role::Button, "+work").rect();
    assert!(
        window.contains_rect(tag) && tag.max.y <= total.min.y,
        "{tag:?} {total:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_tap_at_the_edge_of_an_about_links_row_opens_it_for_a_finger() {
    let dir = temp_dir("ui-touch-link");
    let mut harness = app_on(&dir, PORTRAIT, true);
    harness.state_mut().about = true;
    harness.run();
    let link = harness.get_by_label("Website").rect();
    let edge = egui::pos2(link.center().x, link.min.y + 2.0);
    harness.event(egui::Event::PointerMoved(edge));
    harness.run();
    // Not `drop_at`, whose last frame is the pointer leaving, without the command.
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: edge,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    harness.step();
    let opened: Vec<_> = (harness.output().platform_output.commands.iter())
        .filter_map(|command| match command {
            egui::OutputCommand::OpenUrl(open) => Some(open.url.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(opened, ["https://rtm.brcha.com"], "{link:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[rstest]
#[case::menu_button(false)]
#[case::row_menu(true)]
fn the_tap_that_closes_a_menu_does_not_open_the_row_under_it(#[case] row_menu: bool) {
    let dir = temp_dir("ui-touch-dismiss");
    let mut harness = app_on(&dir, LANDSCAPE, true);
    let child = harness.get_by_role_and_label(Role::Label, "Child").rect();
    let blank = egui::pos2(LANDSCAPE.x - 30.0, child.center().y);
    let tap = |harness: &mut Harness<'_, App>| {
        harness.drag_at(blank);
        harness.drop_at(blank);
        harness.run();
    };
    // The menu button's, in the header above the list, and a row's.
    if row_menu {
        harness
            .get_by_role_and_label(Role::Label, "Child")
            .click_secondary();
    } else {
        harness.get_by_label("Menu").click();
    }
    harness.run();
    assert!(egui::Popup::is_any_open(&harness.ctx));
    tap(&mut harness);
    assert!(!egui::Popup::is_any_open(&harness.ctx));
    assert!(harness.state().editing.is_none(), "row menu: {row_menu}");
    tap(&mut harness);
    assert!(harness.state().editing.is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_filled_buttons_label_stands_in_its_middle_for_a_finger() {
    let dir = temp_dir("ui-touch-label");
    let harness = app_on(&dir, PORTRAIT, true);
    let button = harness.get_by_role_and_label(Role::Button, "Add").rect();
    let label = (harness.output().shapes.iter())
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.text() == "Add" => {
                Some(text.galley.rect.translate(text.pos.to_vec2()))
            }
            _ => None,
        })
        .expect("the button's label is painted");
    assert!(
        (label.center().y - button.center().y).abs() <= 1.0,
        "{label:?} in {button:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}
