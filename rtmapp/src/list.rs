use std::collections::HashSet;
use std::ops::Range;

use chrono::{Datelike, NaiveDate};
use eframe::egui::{
    self, Color32, FontId, Frame, Galley, Margin, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui,
    epaint::TextShape,
    text::{CCursor, LayoutJob, TextFormat},
};
use todotxt::{TodoContext, TodoItem, TodoLibrary, TodoProject, TreeRow, Uuid, WordKind};

use crate::config::AppConfig;
use crate::edit::MoveTarget;
use crate::theme::{self, Palette};

/// Items without a due date first, then by due date (earliest first, latest with `reverse_sort`),
/// then by priority (none last).
pub fn visible(items: &[TodoItem], config: &AppConfig, today: NaiveDate) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..items.len())
        .filter(|&i| {
            let item = &items[i];
            (config.show_future_items || !item.is_future(today))
                && (config.show_completed_items || !item.done)
                && !(config.hide_no_date && item.due.is_none())
        })
        .collect();
    // Stable, so equal keys keep file order. `None` sorts before `Some`: undated items first.
    indices.sort_by_key(|&i| {
        let item = &items[i];
        let date = item.due.map(|due| {
            let days = due.num_days_from_ce();
            if config.reverse_sort { -days } else { days }
        });
        (date, item.priority.priority.unwrap_or(u8::MAX))
    });
    indices
}

/// The rows to show: the items `visible` lists, narrowed to the tag selection (`projects`,
/// `contexts`) when there is one, as a tree. The order among top-level items and among the
/// sub-items of one parent is that of `visible`; an item whose parent is not shown hangs under its
/// nearest shown parent.
pub fn rows(
    library: &TodoLibrary,
    config: &AppConfig,
    today: NaiveDate,
    projects: &[TodoProject],
    contexts: &[TodoContext],
) -> Vec<TreeRow> {
    let mut shown = visible(&library.items, config, today);
    if !projects.is_empty() || !contexts.is_empty() {
        let tagged = library.filter_items(projects, contexts);
        shown.retain(|i| tagged.binary_search(i).is_ok());
    }
    library.tree_order(&shown)
}

/// What an item has under it in the list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubItems {
    /// No sub-item is in the list.
    None,
    /// Its sub-items are shown below it.
    Shown,
    /// Its sub-items are collapsed: this many rows, at every level, are left out.
    Hidden(usize),
}

/// A row to draw: an item's file index, its depth and what it has under it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Row {
    pub index: usize,
    pub depth: usize,
    pub sub_items: SubItems,
}

/// `rows` without what the items in `collapsed` (by `uuid:`) hide, with what each row has under it.
/// A collapsed item hides what hangs under its row: one that is itself not in `rows` hides
/// nothing, so its sub-items, which hang under another row then, stay reachable.
pub fn fold(items: &[TodoItem], rows: &[TreeRow], collapsed: &HashSet<Uuid>) -> Vec<Row> {
    let deeper = |at: usize, depth: usize| rows.get(at).is_some_and(|row| row.depth > depth);
    let mut folded = Vec::with_capacity(rows.len());
    let mut at = 0;
    while at < rows.len() {
        let TreeRow { index, depth } = rows[at];
        at += 1;
        let mut hidden = 0;
        if (items[index].uuid).is_some_and(|uuid| collapsed.contains(&uuid)) {
            while deeper(at, depth) {
                at += 1;
                hidden += 1;
            }
        }
        let sub_items = match hidden {
            0 if deeper(at, depth) => SubItems::Shown,
            0 => SubItems::None,
            n => SubItems::Hidden(n),
        };
        folded.push(Row {
            index,
            depth,
            sub_items,
        });
    }
    folded
}

/// How far a sub-item's row is moved right per level: the checkbox and the gap after it.
const INDENT: f32 = 24.0;

/// The space before a row at `depth` in a list `width` wide: never more than half of it, so a very
/// deep tree keeps room for its text.
fn indent(depth: usize, width: f32) -> f32 {
    (depth as f32 * INDENT).min(width / 2.0)
}

/// What a click on a row asks for, by the item's index in the file.
pub enum RowAction {
    /// The checkbox: complete or uncomplete.
    Toggle(usize),
    /// The arrow: hide the item's sub-items, or show them again.
    Collapse(usize),
    /// The text: open the edit dialog.
    Edit(usize),
    /// A `+project` in the text: toggle it in the filter.
    Project(TodoProject),
    /// A `@context` in the text: toggle it in the filter.
    Context(TodoContext),
    /// The menu's Add sub-item: the add row adds sub-items of this item.
    AddSubItem(usize),
    /// The menu's Make sub-item of…: ask for the new parent by a click in the list.
    MakeSubItem(usize),
    /// The menu's Make top-level item: take the sub-item out from under its parent.
    MakeTopLevel(usize),
    /// A drag started on the row of this item: ask for the new parent by the pointer.
    Drag(usize),
    /// A click on a row that can be the new parent, while the list asks for one, or the release
    /// of a drag over it.
    Picked(usize),
    /// The menu's Move to: ask to move the item to the file.
    Move(usize, MoveTarget),
    /// The menu's Delete: ask to delete the item.
    Delete(usize),
}

/// A `+project`, `@context` or link in a row's text.
#[derive(Clone, Debug, PartialEq)]
enum RowTag {
    Project(TodoProject),
    Context(TodoContext),
    Link(String),
}

/// Where a tag or link is in a row's text: its characters (`+name`, without the space before
/// it).
#[derive(Debug)]
struct TagSpan {
    tag: RowTag,
    chars: Range<usize>,
}

/// Whether two tag names are the same tag: case-insensitive, as in `todotxt`.
pub fn same_tag(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// The list while it asks for the new parent of the item at `moved`.
pub struct Pick<'a> {
    /// The file index of the item that moves.
    pub moved: usize,
    /// The file indices, ascending, of the items that can be its parent.
    pub parents: &'a [usize],
    /// The item is dragged: the parent is the row the primary button is released over, and no row
    /// shifts, as there is no line above the list.
    pub drag: bool,
}

/// Rows for `rows`, the items to show, in that order, each `INDENT` further right per level and
/// each with a column for the arrow before its checkbox, with the tags in the selection
/// (`projects`, `contexts`) in bold. A right click on a row opens its menu, which offers a move to
/// each of `targets`; there is none for `None`. A press on the row of an open item that moves
/// more than a few points, or is held, starts a drag (`Drag`) when `targets` is given, no touch
/// screen was seen and no parent is picked. With `pick`, the rows that can be the parent report a
/// click anywhere on them, or the release of a drag over them, as `Picked`, the moved row is
/// tinted, every other row is dimmed and none has a menu. A dragged row held near the list's top
/// or bottom edge scrolls it. Returns what was clicked this frame.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    items: &[TodoItem],
    rows: &[Row],
    projects: &[TodoProject],
    contexts: &[TodoContext],
    targets: Option<&[MoveTarget]>,
    pick: Option<&Pick>,
) -> Option<RowAction> {
    let mut clicked = None;
    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
    let fingers = theme::touch(ui);
    // As the last frame left it, since a tap outside closes a menu before the rows see the tap.
    let popup_id = ui.scope_id().with("popup-open");
    let popup_was_open = ui.data(|d| d.get_temp(popup_id).unwrap_or(false));
    // A touch screen scrolls by a drag on the rows; the item's menu is the way there.
    let touch = ui.input(|i| i.has_touch_screen());
    let dragging = pick.is_some_and(|pick| pick.drag);
    let dropped = dragging && ui.input(|i| i.pointer.primary_released());
    if dragging {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if dragging {
                edge_scroll(ui);
            }
            for (
                i,
                &Row {
                    index,
                    depth,
                    sub_items,
                },
            ) in rows.iter().enumerate()
            {
                let item = &items[index];
                let pickable = pick.is_some_and(|pick| pick.parents.binary_search(&index).is_ok());
                let moved = pick.is_some_and(|pick| pick.moved == index);
                let fill = if item.done {
                    p.done_bg
                } else if moved {
                    theme::BLUE.gamma_multiply(0.12)
                } else {
                    Color32::TRANSPARENT
                };
                // Filled below once the pointer is known to be over the row.
                let highlight = ui.painter().add(Shape::Noop);
                // The sense of an open row does not change under a drag that is running. The bare
                // flags, as `Sense::drag()` would also make the row a Tab stop.
                let draggable = !item.done && !touch && (targets.is_some() || dragging);
                // Senses clicks itself, below the row's widgets, so a right click on the blank part
                // of the row reaches the menu while the checkbox and the text keep theirs; only
                // the row senses drags, and the widgets above it keep their clicks.
                let row = ui.scope_builder(
                    egui::UiBuilder::new()
                        .id_salt(("row", index))
                        .sense(if draggable {
                            Sense::CLICK | Sense::DRAG
                        } else {
                            Sense::CLICK
                        }),
                    |ui| {
                        Frame::new()
                            .fill(fill)
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.set_min_height(25.0);
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    ui.add_space(indent(depth, ui.available_width()));
                                    // For a finger the arrow's and the checkbox's hit areas are
                                    // `TOUCH` wide; these spaces and `LEAN` keep them apart.
                                    if fingers {
                                        ui.add_space(3.0);
                                    }
                                    if arrow(ui, p, item, index, sub_items) {
                                        clicked = Some(RowAction::Collapse(index));
                                    }
                                    if fingers {
                                        ui.add_space(3.0);
                                    }
                                    // After the arrow, which keeps working in every row.
                                    if pick.is_some() && !pickable && !moved {
                                        ui.disable();
                                    }
                                    if checkbox(ui, p, item, index, pick.is_none()) {
                                        clicked = Some(RowAction::Toggle(index));
                                    }
                                    ui.add_space(if fingers { 3.5 } else { 10.0 });
                                    // Filled in below once the label's rect is known.
                                    let hover_bg = ui.painter().add(Shape::Noop);
                                    let wrap = ui.available_width() - 8.0;
                                    let (job, tags) = row_job(p, item, wrap, projects, contexts);
                                    // Labels inside a horizontal layout do not wrap unless told
                                    // to. Not selectable, or a click would start a text selection
                                    // instead. Laid out here and painted below, as `Label::ui`
                                    // does, so that a click can be mapped to the tag under the
                                    // pointer.
                                    let (pos, galley, text) = egui::Label::new(job)
                                        .wrap_mode(egui::TextWrapMode::Wrap)
                                        .selectable(false)
                                        .sense(if pick.is_none() || pickable {
                                            Sense::click()
                                        } else {
                                            Sense::hover()
                                        })
                                        .layout_in_ui(ui);
                                    text.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::Role::Label,
                                            ui.is_enabled(),
                                            galley.text(),
                                        )
                                    });
                                    let text = if pick.is_none() || pickable {
                                        text.on_hover_cursor(egui::CursorIcon::PointingHand)
                                    } else {
                                        text
                                    };
                                    if let Some(targets) = targets {
                                        text.context_menu(|ui| {
                                            row_menu(ui, item, index, targets, &mut clicked)
                                        });
                                    }
                                    // No tag is underlined or clicked while a parent is picked.
                                    let hovered = (text.hover_pos())
                                        .filter(|_| pick.is_none())
                                        .and_then(|at| tag_at(&galley, pos, at, &tags));
                                    // A lifted finger leaves no hover position.
                                    let tapped = (text.interact_pointer_pos())
                                        .and_then(|at| tag_at(&galley, pos, at, &tags));
                                    if ui.is_rect_visible(text.rect) {
                                        // The hovered tag is underlined glyph by glyph:
                                        // `LayoutJob` merges it with the space before it into one
                                        // section. Links are always underlined, through their
                                        // format.
                                        let underlined = hovered.and_then(|span| match &span.tag {
                                            RowTag::Project(_) => Some((span, p.project)),
                                            RowTag::Context(_) => Some((span, p.context)),
                                            RowTag::Link { .. } => None,
                                        });
                                        if let Some((span, color)) = underlined {
                                            for glyph in glyph_rects(&galley, span.chars.clone()) {
                                                let glyph = glyph.translate(pos.to_vec2());
                                                ui.painter().hline(
                                                    glyph.x_range(),
                                                    glyph.bottom() - 1.5,
                                                    Stroke::new(1.0, color),
                                                );
                                            }
                                        }
                                        // `Label::ui`'s underline while the text has keyboard
                                        // focus.
                                        let color = ui.style().interact(&text).text_color();
                                        let underline = if text.has_focus() || text.highlighted() {
                                            Stroke::new(1.0, color)
                                        } else {
                                            Stroke::NONE
                                        };
                                        ui.painter().add(
                                            TextShape::new(pos, galley, color)
                                                .with_underline(underline),
                                        );
                                    }
                                    if text.hovered() {
                                        ui.painter().set(
                                            hover_bg,
                                            Shape::rect_filled(
                                                text.rect.expand(2.0),
                                                2.0,
                                                Color32::from_black_alpha(8),
                                            ),
                                        );
                                    }
                                    // Not the second click of a double-click, nor the third of a
                                    // triple-click: the menu is drawn over the rows, so it would
                                    // pick the row under the menu's entry.
                                    if pickable
                                        && text.clicked()
                                        && !text.double_clicked()
                                        && !text.triple_clicked()
                                    {
                                        clicked = Some(RowAction::Picked(index));
                                    } else if pick.is_none() && text.clicked() {
                                        match tapped.map(|span| &span.tag) {
                                            Some(RowTag::Project(project)) => {
                                                clicked = Some(RowAction::Project(project.clone()));
                                            }
                                            Some(RowTag::Context(context)) => {
                                                clicked = Some(RowAction::Context(context.clone()));
                                            }
                                            // Handed to the OS's handler; the item is left alone.
                                            Some(RowTag::Link(url)) => {
                                                ui.ctx().open_url(egui::OpenUrl::new_tab(url))
                                            }
                                            None => clicked = Some(RowAction::Edit(index)),
                                        }
                                    }
                                });
                            })
                    },
                );
                if let Some(targets) = targets {
                    (row.response)
                        .context_menu(|ui| row_menu(ui, item, index, targets, &mut clicked));
                }
                if pick.is_none() && row.response.drag_started_by(egui::PointerButton::Primary) {
                    clicked = Some(RowAction::Drag(index));
                }
                // For a finger the blank part of a row opens the item, as its text does.
                if fingers && pick.is_none() && !popup_was_open && row.response.clicked() {
                    clicked = Some(RowAction::Edit(index));
                }
                if pickable {
                    if row.response.contains_pointer() {
                        ui.painter().set(
                            highlight,
                            Shape::rect_filled(
                                row.response.rect,
                                0.0,
                                p.border.gamma_multiply(0.5),
                            ),
                        );
                    }
                    if dropped && row.response.contains_pointer() {
                        clicked = Some(RowAction::Picked(index));
                    }
                    if row.response.clicked()
                        && !row.response.double_clicked()
                        && !row.response.triple_clicked()
                    {
                        clicked = Some(RowAction::Picked(index));
                    }
                }
                if i + 1 < rows.len() {
                    let rect = row.response.rect;
                    ui.painter().hline(
                        rect.x_range(),
                        rect.bottom() - 0.5,
                        Stroke::new(1.0, p.border),
                    );
                }
            }
        });
    let popup_open = egui::Popup::is_any_open(ui.ctx());
    ui.data_mut(|d| d.insert_temp(popup_id, popup_open));
    clicked
}

/// How close to the list's top or bottom edge a dragged row scrolls it, in points.
const EDGE_SCROLL_ZONE: f32 = 24.0;

/// How fast a dragged row held in that zone scrolls the list, in points per second.
const EDGE_SCROLL_SPEED: f32 = 400.0;

/// Scrolls the list the content `ui` is in while the pointer is inside its visible part and within
/// `EDGE_SCROLL_ZONE` of its top or bottom edge, so that a new parent out of view can be reached.
fn edge_scroll(ui: &Ui) {
    let Some(pos) = ui.input(|i| i.pointer.latest_pos()) else {
        return;
    };
    let view = ui.clip_rect();
    // Positive moves the content down, towards the first row.
    let towards = if !view.contains(pos) {
        return;
    } else if pos.y < view.top() + EDGE_SCROLL_ZONE {
        1.0
    } else if pos.y > view.bottom() - EDGE_SCROLL_ZONE {
        -1.0
    } else {
        return;
    };
    let dt = ui.input(|i| i.stable_dt).min(0.1);
    ui.scroll_with_delta_animation(
        egui::vec2(0.0, towards * EDGE_SCROLL_SPEED * dt),
        egui::style::ScrollAnimation::none(),
    );
    ui.ctx().request_repaint();
}

/// The entries of a row's menu; each closes it. Make sub-item of… is left out on a done item, Make
/// top-level item unless the item is an open sub-item, and Move to without `targets`.
fn row_menu(
    ui: &mut Ui,
    item: &TodoItem,
    index: usize,
    targets: &[MoveTarget],
    clicked: &mut Option<RowAction>,
) {
    let add = ui.add_enabled(!item.done, egui::Button::new("Add sub-item"));
    if add.clicked() {
        *clicked = Some(RowAction::AddSubItem(index));
        ui.close();
    }
    if !item.done && ui.button("Make sub-item of…").clicked() {
        *clicked = Some(RowAction::MakeSubItem(index));
        ui.close();
    }
    if !item.done && item.sub.is_some() && ui.button("Make top-level item").clicked() {
        *clicked = Some(RowAction::MakeTopLevel(index));
        ui.close();
    }
    if !targets.is_empty() {
        ui.menu_button("Move to", |ui| {
            for target in targets {
                if ui.button(&target.name).clicked() {
                    *clicked = Some(RowAction::Move(index, target.clone()));
                    ui.close();
                }
            }
        });
    }
    if ui.button("Delete").clicked() {
        *clicked = Some(RowAction::Delete(index));
        ui.close();
    }
}

/// The arrow and the checkbox stand closer together than `TOUCH`, so for a finger their hit areas
/// lean this far apart and meet halfway. The far ends are lost to the list's edge and to the text,
/// which leaves each about 35 px wide.
const LEAN: f32 = 8.5;

/// The hit area of a row's 14 px glyph at `rect`: `grow` px around it, or for a finger `TOUCH`
/// each way, `lean` px right of it, from the row's top edge down (the glyph is 17 px below it).
fn hit_area(ui: &Ui, rect: Rect, grow: f32, lean: f32) -> Rect {
    if theme::touch(ui) {
        let center = rect.center() + egui::vec2(lean, 5.0);
        Rect::from_center_size(center, egui::Vec2::splat(theme::TOUCH))
    } else {
        rect.expand(grow)
    }
}

/// The column before a row's checkbox: the arrow that collapses or expands the item's sub-items,
/// painted for the same reason as the checkbox; the column stays free for an item without any.
/// Returns whether it was clicked. `index` is the item's file index, for a stable widget id. Its
/// accessible name says what a click does, as egui does not respond to the Expand and Collapse
/// actions of assistive technology.
fn arrow(ui: &mut Ui, p: &Palette, item: &TodoItem, index: usize, sub_items: SubItems) -> bool {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
    let (name, hover) = match sub_items {
        SubItems::None => return false,
        SubItems::Shown => ("Collapse", "Collapse".to_owned()),
        SubItems::Hidden(n) => {
            let noun = if n == 1 { "sub-item" } else { "sub-items" };
            ("Expand", format!("Expand ({n} {noun})"))
        }
    };
    // A larger hit area that leaves the layout alone, clear of the checkbox's.
    let response = ui.interact(
        hit_area(ui, rect, 5.0, -LEAN),
        ui.make_persistent_id(("arrow", index)),
        Sense::click(),
    );
    response.widget_info(|| {
        let label = format!("{name} {}", item.description);
        egui::WidgetInfo::labeled(egui::Role::Button, true, label)
    });
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hover);
    let color = if response.hovered() || response.has_focus() {
        p.text
    } else {
        p.muted
    };
    let c = rect.center();
    let points = if sub_items == SubItems::Shown {
        [(-4.0, -2.0), (0.0, 2.0), (4.0, -2.0)]
    } else {
        [(-2.0, -4.0), (2.0, 0.0), (-2.0, 4.0)]
    };
    let points = points.iter().map(|&(x, y)| c + egui::vec2(x, y)).collect();
    ui.painter()
        .add(Shape::line(points, Stroke::new(1.5, color)));
    response.clicked()
}

/// Painted, because the ☐ and ☑ glyphs are missing from most fonts (see "Look" in
/// `doc/rtmapp.md`). Returns whether it was clicked. `index` is the item's file index, for a
/// stable widget id. Not `live` while a parent is picked: it senses no click, so a click on it
/// reaches the row, and shows no hover colour or hint.
fn checkbox(ui: &mut Ui, p: &Palette, item: &TodoItem, index: usize, live: bool) -> bool {
    let done = item.done;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
    // A larger hit area that leaves the layout alone.
    let response = ui.interact(
        hit_area(ui, rect, 3.0, LEAN),
        ui.make_persistent_id(("toggle", index)),
        if live { Sense::click() } else { Sense::hover() },
    );
    // A painted box has no accessible name; screen readers (and the UI tests) find it by the item.
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, live, done, &item.description)
    });
    let response = if live {
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if done { "Uncomplete" } else { "Complete" })
    } else {
        response
    };
    // Grey turns green on hover, and green turns grey.
    let (normal, hovered) = if done {
        (theme::GREEN, p.done_text)
    } else {
        (p.done_text, theme::GREEN)
    };
    let color = if live && response.hovered() {
        hovered
    } else {
        normal
    };
    ui.painter()
        .rect_stroke(rect, 2.0, Stroke::new(1.3, color), StrokeKind::Inside);
    if done {
        let origin = rect.left_top();
        ui.painter().add(Shape::line(
            vec![
                origin + egui::vec2(3.0, 7.0),
                origin + egui::vec2(6.0, 10.0),
                origin + egui::vec2(11.0, 4.0),
            ],
            Stroke::new(1.6, color),
        ));
    }
    response.clicked()
}

/// The text of a row: the priority, then the words of the line after its head as they are written,
/// with `+project`, `@context`, `due:`, `rec:` and `t:` in their own colours. A done item is struck
/// through entirely. Tags in the selection (`projects`, `contexts`) are bold; links in the words
/// are underlined in the link colour. Also returns where the tags and links are.
fn row_job(
    p: &Palette,
    item: &TodoItem,
    wrap: f32,
    projects: &[TodoProject],
    contexts: &[TodoContext],
) -> (LayoutJob, Vec<TagSpan>) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    let main = if item.done { p.done_text } else { p.text };
    let mut chars = 0;
    // Appends `text` and returns its characters.
    let mut add = |job: &mut LayoutJob, text: &str, font: FontId, color: Color32| {
        let mut format = TextFormat::simple(font, color);
        if item.done {
            format.strikethrough = Stroke::new(1.0, color);
        }
        job.append(text, 0.0, format);
        let start = chars;
        chars += text.chars().count();
        start..chars
    };

    if let Some(n) = item.priority.priority {
        let color = theme::priority_color(n).unwrap_or(main);
        let letter = char::from(b'A' + n.min(25));
        add(&mut job, &format!("({letter}) "), theme::bold(11.9), color);
    }
    let mut tags = Vec::new();
    let mut first = true;
    // shortcut: every row prints and reads its line again each frame; keep the words per item if
    // long lists turn slow.
    for (kind, word) in item.words() {
        let (font, color) = match kind {
            WordKind::Word => (FontId::proportional(14.0), main),
            WordKind::Project => (FontId::proportional(11.9), p.project),
            WordKind::Context => (FontId::proportional(11.9), p.context),
            WordKind::Due => (FontId::proportional(11.2), p.due),
            WordKind::Recurrence => (FontId::proportional(11.2), p.recurrence),
            WordKind::Threshold => (FontId::proportional(11.2), p.threshold),
            // The priority is shown in front; `uuid:` and `sub:` link sub-items and stay hidden.
            WordKind::Pri | WordKind::Uuid | WordKind::Sub => continue,
        };
        if !first {
            add(&mut job, " ", font.clone(), color);
        }
        first = false;
        match kind {
            WordKind::Word => {
                let mut plain = 0;
                for link in links(&word) {
                    add(&mut job, &word[plain..link.start], font.clone(), main);
                    let chars = add(&mut job, &word[link.clone()], font.clone(), p.link);
                    // The link colour differs from the text's, so `append` gave the link its own
                    // section.
                    if let Some(section) = job.sections.last_mut() {
                        section.format.underline = Stroke::new(1.0, p.link);
                    }
                    let tag = RowTag::Link(word[link.clone()].to_owned());
                    tags.push(TagSpan { tag, chars });
                    plain = link.end;
                }
                add(&mut job, &word[plain..], font, main);
            }
            WordKind::Project | WordKind::Context => {
                let name = word[1..].to_owned();
                let (selected, tag) = if kind == WordKind::Project {
                    let selected = projects.iter().any(|s| same_tag(&s.name, &name));
                    (selected, RowTag::Project(TodoProject { name }))
                } else {
                    let selected = contexts.iter().any(|s| same_tag(&s.name, &name));
                    (selected, RowTag::Context(TodoContext { name }))
                };
                let font = if selected { theme::bold(11.9) } else { font };
                let chars = add(&mut job, &word, font, color);
                tags.push(TagSpan { tag, chars });
            }
            _ => {
                add(&mut job, &word, font, color);
            }
        }
    }
    (job, tags)
}

/// What a link starts with, in any case. `file://` is left out: the file may come from a shared
/// repository, and a click would hand a local path to the OS to open or run.
const LINK_SCHEMES: [&str; 3] = ["http://", "https://", "mailto:"];

/// The byte ranges of the links in `text`. A link starts with one of `LINK_SCHEMES` at the start
/// of a word or after a character that is not an ASCII letter or digit (`(https://…`,
/// `url:https://…`, whose `url:` stays outside), and ends with the word, less trailing
/// punctuation; a trailing `)` goes only while the link has more `)` than `(`, so
/// `…/Rust_(language)` keeps its own (GitHub's autolink rule). A scheme alone is no link.
// shortcut: one link per word, so two URLs joined by a comma make one link; scan the rest of the
// word if that turns up in real lists.
fn links(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    for word in text.split(char::is_whitespace) {
        // `split` yields slices of `text`, so the pointers give the word's offset.
        let offset = word.as_ptr() as usize - text.as_ptr() as usize;
        let mut before = None;
        let start = word.char_indices().find_map(|(i, c)| {
            let starts_here = !before.is_some_and(|b: char| b.is_ascii_alphanumeric());
            before = Some(c);
            let scheme = (LINK_SCHEMES.iter()).find(|scheme| {
                (word.get(i..i + scheme.len())).is_some_and(|w| w.eq_ignore_ascii_case(scheme))
            });
            scheme
                .filter(|_| starts_here)
                .map(|scheme| (i, scheme.len()))
        });
        let Some((start, scheme)) = start else {
            continue;
        };
        let mut end = word.len();
        while let Some(last) = word[start..end].chars().next_back() {
            let link = &word[start..end];
            let trailing = match last {
                '.' | ',' | ':' | ';' | '!' | '?' | '\'' | '"' | '*' | '_' | '~' | ']' | '>' => {
                    true
                }
                ')' => link.matches(')').count() > link.matches('(').count(),
                _ => false,
            };
            if !trailing {
                break;
            }
            end -= last.len_utf8();
        }
        if end > start + scheme {
            found.push(offset + start..offset + end);
        }
    }
    found
}

/// The tag whose glyphs are under `at`, in `galley` painted at `origin`. Checked glyph by glyph, so
/// that the space around the text (after a short line, between rows) hits no tag.
fn tag_at<'a>(galley: &Galley, origin: Pos2, at: Pos2, tags: &'a [TagSpan]) -> Option<&'a TagSpan> {
    let at = (at - origin).to_pos2();
    (tags.iter()).find(|span| glyph_rects(galley, span.chars.clone()).any(|r| r.contains(at)))
}

/// The rectangles of the characters `chars` in `galley`, relative to its origin, as high as their
/// rows.
fn glyph_rects(galley: &Galley, chars: Range<usize>) -> impl Iterator<Item = Rect> + '_ {
    chars.filter_map(|c| {
        let start = galley.pos_from_cursor(CCursor::new(c));
        let end = galley.pos_from_cursor(CCursor::new(c + 1));
        // The end of the last character on a row is on that row; skip anything else.
        (start.min.y == end.min.y)
            .then(|| Rect::from_min_max(start.min, egui::pos2(end.min.x, start.max.y)))
    })
}

#[cfg(test)]
#[path = "tests/list_filter_tests.rs"]
mod filter_tests;

#[cfg(test)]
#[path = "tests/list_rows_tests.rs"]
mod rows_tests;

#[cfg(test)]
#[path = "tests/list_links_tests.rs"]
mod links_tests;

#[cfg(test)]
#[path = "tests/list_tree_tests.rs"]
mod tree_tests;

#[cfg(test)]
#[path = "tests/list_fold_tests.rs"]
mod fold_tests;
