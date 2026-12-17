//! The app in a window 360 px wide, the narrowest it supports: everything stays inside it.

use super::support_tests::*;
use super::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

const NARROW: egui::Vec2 = egui::vec2(360.0, 650.0);

const ERROR: &str = "Could not push to origin: the remote rejected the update because the branch \
                     is protected and needs a pull request first";

/// Whether the node named `label` lies within the window.
fn inside(harness: &Harness<'_, App>, label: &str) -> bool {
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, harness.ctx.content_rect().size());
    window
        .expand(0.5)
        .contains_rect(harness.get_by_label(label).rect())
}

/// The title bar of the app on a synced file, with `ERROR` as its sync line, in a window of `size`.
fn with_error(dir: &Path, size: egui::Vec2) -> Harness<'static, App> {
    let mut harness = synced_harness_in(dir, size);
    settle(&mut harness);
    harness.state_mut().repos[0].status = Some(ERROR.to_owned());
    harness.run();
    harness
}

#[test]
fn the_title_bar_keeps_its_buttons_and_the_title_gives_way_to_rtm() {
    let dir = remote_and_clones("ui-narrow-title", "Alpha\n");
    let mut harness = synced_harness_in(&dir, NARROW);
    settle(&mut harness);

    for button in ["Menu", "Show sidebar", "Sync now"] {
        assert!(inside(&harness, button), "{button}");
    }
    harness.get_by_label("Sync now");
    harness.get_by_label("RTM");
    assert!(harness.query_by_label("Rusty Todo.txt Manager").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_long_sync_error_covers_neither_the_title_nor_a_button() {
    let dir = remote_and_clones("ui-narrow-error", "Alpha\n");
    let harness = with_error(&dir, NARROW);

    harness.get_by_label("RTM");
    let title = harness.get_by_label("RTM").rect();
    let sync = harness.get_by_label("Sync now").rect();
    let status = harness.get_by_label_contains("Could not push").rect();
    assert!(status.min.x >= title.max.x, "{status:?} {title:?}");
    assert!(status.max.x <= sync.min.x, "{status:?} {sync:?}");
    assert!(inside(&harness, "Sync now"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_wide_window_keeps_the_full_title_with_the_same_error() {
    let dir = remote_and_clones("ui-wide-error", "Alpha\n");
    let harness = with_error(&dir, WIDE);

    let title = harness.get_by_label("Rusty Todo.txt Manager").rect();
    let sync = harness.get_by_label("Sync now").rect();
    let status = harness.get_by_label_contains("Could not push").rect();
    assert!(harness.query_by_label("RTM").is_none());
    assert!(status.min.x >= title.max.x);
    assert!(status.max.x <= sync.min.x);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn without_sync_the_full_title_fits_beside_the_buttons() {
    let dir = temp_dir("ui-narrow-title-alone");
    let harness = harness_in(&dir, "Alpha\n", closed_url(), NARROW, |_| {});

    assert!(inside(&harness, "Rusty Todo.txt Manager"));
    assert!(inside(&harness, "Menu"));
    assert!(inside(&harness, "Show sidebar"));
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(feature = "update-check")]
#[test]
fn the_update_notice_wraps_its_text_and_keeps_its_buttons() {
    let dir = temp_dir("ui-narrow-notice-wrap");
    let (url, server) = serve_release("999.0.0");
    let mut harness = harness_in(&dir, "Alpha\n", url, NARROW, |config| {
        config.check_for_updates = true;
    });
    harness.state_mut().updates.set(true, Instant::now());
    wait_for_notice(&mut harness);
    server.join().unwrap();
    harness.run();

    let text = harness.get_by_label(NOTICE).rect();
    let download = harness.get_by_label("Download").rect();
    assert!(inside(&harness, NOTICE));
    assert!(inside(&harness, "Download"));
    assert!(inside(&harness, "Close the update notice"));
    assert!(text.max.x <= download.min.x);
    // Two lines: the text does not fit beside the buttons.
    assert!(text.height() > 20.0, "{text:?}");
    let _ = std::fs::remove_dir_all(dir);
}
