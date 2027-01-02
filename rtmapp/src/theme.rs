//! Colours, fonts and egui styling; see "Look" in `doc/rtmapp.md`.

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, RichText, Stroke, Theme, Ui,
};

use egui::text::CCursorRange;
use egui::text_edit::TextEditState;

use crate::clipboard;

pub struct Palette {
    pub bg: Color32,
    pub header: Color32,
    pub panel: Color32,
    pub border: Color32,
    pub info_bg: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub done_bg: Color32,
    pub done_text: Color32,
    pub project: Color32,
    /// Links in an item's text: not the project blue nor the recurrence colour, so they look like
    /// neither chip.
    pub link: Color32,
    pub context: Color32,
    pub due: Color32,
    pub recurrence: Color32,
    pub threshold: Color32,
    pub input_bg: Color32,
    pub input_border: Color32,
    /// Focused form field border and glow.
    pub focus: Color32,
    pub dialog_bg: Color32,
    /// Transparent in light: only the dark theme gives the dialog a border.
    pub dialog_border: Color32,
    pub cal_bg: Color32,
    pub cal_border: Color32,
    /// Month name, year and arrows.
    pub cal_header: Color32,
    pub cal_weekday: Color32,
    pub cal_text: Color32,
    /// Days of the previous and next month.
    pub cal_dim: Color32,
    pub cal_hover: Color32,
    /// Today's ring, and its fill on hover.
    pub cal_today: Color32,
    pub cal_selected: Color32,
    pub cal_selected_text: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub(crate) const LIGHT: Palette = Palette {
    bg: rgb(0xf5, 0xf5, 0xf5),
    header: rgb(0x24, 0x29, 0x2e),
    panel: rgb(0xff, 0xff, 0xff),
    border: rgb(0xe1, 0xe4, 0xe8),
    info_bg: rgb(0xf6, 0xf8, 0xfa),
    text: rgb(0x21, 0x35, 0x47),
    muted: rgb(0x58, 0x60, 0x69),
    done_bg: rgb(0xf6, 0xf8, 0xfa),
    done_text: rgb(0x6a, 0x73, 0x7d),
    project: rgb(0x03, 0x66, 0xd6),
    link: rgb(0x6f, 0x42, 0xc1),
    context: rgb(0x6a, 0x73, 0x7d),
    due: rgb(0xe7, 0x4c, 0x3c),
    recurrence: rgb(0x9b, 0x59, 0xb6),
    threshold: rgb(0x95, 0xa5, 0xa6),
    input_bg: rgb(0xff, 0xff, 0xff),
    input_border: rgb(0xd1, 0xd5, 0xda),
    focus: BLUE,
    dialog_bg: rgb(0xff, 0xff, 0xff),
    dialog_border: Color32::TRANSPARENT,
    cal_bg: rgb(0xff, 0xff, 0xff),
    cal_border: rgb(0xe6, 0xe6, 0xe6),
    cal_header: rgb(0x1a, 0x1a, 0x1a),
    cal_weekday: rgb(0x75, 0x75, 0x75),
    cal_text: rgb(0x39, 0x39, 0x39),
    cal_dim: rgb(0xc4, 0xc4, 0xc4),
    cal_hover: rgb(0xe6, 0xe6, 0xe6),
    cal_today: rgb(0x95, 0x9e, 0xa9),
    cal_selected: rgb(0x56, 0x9f, 0xf7),
    cal_selected_text: rgb(0xff, 0xff, 0xff),
};

const DARK: Palette = Palette {
    bg: rgb(0x0d, 0x11, 0x17),
    header: rgb(0x16, 0x1b, 0x22),
    panel: rgb(0x16, 0x1b, 0x22),
    border: rgb(0x30, 0x36, 0x3d),
    info_bg: rgb(0x21, 0x26, 0x2d),
    text: rgb(0xc9, 0xd1, 0xd9),
    muted: rgb(0x8b, 0x94, 0x9e),
    done_bg: rgb(0x21, 0x26, 0x2d),
    done_text: rgb(0x8b, 0x94, 0x9e),
    project: rgb(0x58, 0xa6, 0xff),
    link: rgb(0xd2, 0xa8, 0xff),
    context: rgb(0x8b, 0x94, 0x9e),
    due: rgb(0xf8, 0x51, 0x49),
    recurrence: rgb(0xbc, 0x8c, 0xff),
    threshold: rgb(0x8b, 0x94, 0x9e),
    input_bg: rgb(0x0d, 0x11, 0x17),
    input_border: rgb(0x30, 0x36, 0x3d),
    focus: rgb(0x58, 0xa6, 0xff),
    dialog_bg: rgb(0x16, 0x1b, 0x22),
    dialog_border: rgb(0x30, 0x36, 0x3d),
    cal_bg: rgb(0x16, 0x1b, 0x22),
    cal_border: rgb(0x30, 0x36, 0x3d),
    cal_header: rgb(0xc9, 0xd1, 0xd9),
    cal_weekday: rgb(0x8b, 0x94, 0x9e),
    cal_text: rgb(0xc9, 0xd1, 0xd9),
    cal_dim: rgb(0x4c, 0x52, 0x5a),
    cal_hover: rgb(0x21, 0x26, 0x2d),
    cal_today: rgb(0x8b, 0x94, 0x9e),
    cal_selected: rgb(0x58, 0xa6, 0xff),
    cal_selected_text: rgb(0x0d, 0x11, 0x17),
};

/// Done-item checkbox colour; the same in both themes.
pub const GREEN: Color32 = rgb(0x28, 0xa7, 0x45);

/// Priority colour for A, B and C. Other letters use the text colour.
pub fn priority_color(priority: u8) -> Option<Color32> {
    match priority {
        0 => Some(rgb(0xe7, 0x4c, 0x3c)),
        1 => Some(rgb(0xe6, 0x7e, 0x22)),
        2 => Some(rgb(0xf3, 0x9c, 0x12)),
        _ => None,
    }
}

/// The primary button and the focused input border (both themes for the add row).
pub const BLUE: Color32 = rgb(0x03, 0x66, 0xd6);

pub fn primary_button(ui: &mut Ui, text: &str) -> egui::Response {
    filled_button(ui, text, BLUE, rgb(0x02, 0x56, 0xb9))
}

pub fn success_button(ui: &mut Ui, text: &str) -> egui::Response {
    filled_button(ui, text, GREEN, rgb(0x21, 0x88, 0x38))
}

/// The same in both themes.
pub fn secondary_button(ui: &mut Ui, text: &str) -> egui::Response {
    filled_button(ui, text, rgb(0x6a, 0x73, 0x7d), rgb(0x58, 0x60, 0x69))
}

pub fn danger_button(ui: &mut Ui, text: &str) -> egui::Response {
    filled_button(ui, text, rgb(0xdc, 0x35, 0x45), rgb(0xc8, 0x23, 0x33))
}

/// The smallest hit area where the phone interface is on.
pub const TOUCH: f32 = 44.0;

/// The shade behind a modal.
pub const BACKDROP: Color32 = Color32::from_black_alpha(128);

/// Whether the finger-sized targets are on, which `App::ui` puts in the style.
pub fn touch(ui: &Ui) -> bool {
    ui.spacing().interact_size.x >= TOUCH
}

/// What to allocate for a control drawn at `size`: at least `TOUCH` each way where the targets are
/// on.
pub fn hit_size(ui: &Ui, size: egui::Vec2) -> egui::Vec2 {
    if touch(ui) {
        size.max(egui::Vec2::splat(TOUCH))
    } else {
        size
    }
}

/// Allocates a painted button drawn at `size`, and returns where to paint it: in the middle of
/// its hit area.
fn painted_button(ui: &mut Ui, size: egui::Vec2) -> (egui::Rect, egui::Response) {
    let hit = hit_size(ui, size);
    let (rect, response) = ui.allocate_exact_size(hit, egui::Sense::click());
    (egui::Rect::from_center_size(rect.center(), size), response)
}

/// A painted trash bin as a button (Inter has no such glyph): grey, red when hovered or focused.
/// Square and as tall as the filled buttons (12.6 px text, about 15 px, plus 2 × 10 px padding).
pub fn trash_button(ui: &mut Ui, p: &Palette) -> egui::Response {
    let (rect, response) = painted_button(ui, egui::vec2(35.0, 35.0));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Delete item")
    });
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Delete item");
    let color = if response.hovered() || response.has_focus() {
        p.due
    } else {
        p.muted
    };
    let stroke = Stroke::new(1.5, color);
    let c = rect.center();
    let at = |x: f32, y: f32| c + egui::vec2(x, y);
    let painter = ui.painter();
    // Lid, handle, then the body narrowing towards the bottom, with two ribs.
    painter.line_segment([at(-7.0, -5.0), at(7.0, -5.0)], stroke);
    painter.add(egui::Shape::line(
        vec![at(-2.5, -5.0), at(-2.5, -7.5), at(2.5, -7.5), at(2.5, -5.0)],
        stroke,
    ));
    painter.add(egui::Shape::line(
        vec![at(-5.5, -5.0), at(-4.5, 7.5), at(4.5, 7.5), at(5.5, -5.0)],
        stroke,
    ));
    painter.line_segment([at(-1.8, -2.0), at(-1.6, 4.5)], stroke);
    painter.line_segment([at(1.8, -2.0), at(1.6, 4.5)], stroke);
    if response.has_focus() {
        painter.rect_stroke(rect, 6.0, Stroke::new(1.0, color), egui::StrokeKind::Inside);
    }
    response
}

/// The header's menu button: three painted white bars (☰ is missing from Inter), named "Menu".
pub fn menu_button(ui: &mut Ui) -> egui::Response {
    let (rect, response) = painted_button(ui, egui::vec2(26.0, 26.0));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Menu"));
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Menu");
    let painter = ui.painter();
    if response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 4.0, Color32::from_white_alpha(38));
    }
    let stroke = Stroke::new(2.0, Color32::WHITE);
    for y in [-5.0, 0.0, 5.0] {
        let c = rect.center() + egui::vec2(0.0, y);
        painter.line_segment([c - egui::vec2(7.0, 0.0), c + egui::vec2(7.0, 0.0)], stroke);
    }
    response
}

/// The header's sidebar button: a painted window with its left part marked, filled while the
/// sidebar is `shown`. Named by its action, "Hide sidebar" or "Show sidebar".
pub fn sidebar_button(ui: &mut Ui, shown: bool) -> egui::Response {
    let name = if shown {
        "Hide sidebar"
    } else {
        "Show sidebar"
    };
    let (rect, response) = painted_button(ui, egui::vec2(26.0, 26.0));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(name);
    let painter = ui.painter();
    if response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 4.0, Color32::from_white_alpha(38));
    }
    let stroke = Stroke::new(1.5, Color32::WHITE);
    let window = egui::Rect::from_center_size(rect.center(), egui::vec2(16.0, 12.0));
    let side = egui::Rect::from_min_size(window.min, egui::vec2(5.0, window.height()));
    if shown {
        painter.rect_filled(side, 2.0, Color32::WHITE);
    }
    painter.rect_stroke(window, 2.0, stroke, egui::StrokeKind::Inside);
    painter.vline(side.right(), window.y_range(), stroke);
    response
}

/// The width of `count_button` for `count`: at least 26 px, wider when the number needs it.
pub fn count_width(ui: &Ui, count: usize) -> f32 {
    let number = ui
        .painter()
        .layout_no_wrap(count.to_string(), bold(12.6), Color32::WHITE);
    (number.size().x + 14.0).max(26.0)
}

/// The header's button of a narrow window: the number of open files in a painted outline, named
/// "Open files: <count>".
pub fn count_button(ui: &mut Ui, count: usize) -> egui::Response {
    let size = egui::vec2(count_width(ui, count), 26.0);
    let (rect, response) = painted_button(ui, size);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            ui.is_enabled(),
            format!("Open files: {count}"),
        )
    });
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Open files");
    let painter = ui.painter();
    if response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 4.0, Color32::from_white_alpha(38));
    }
    painter.rect_stroke(
        rect.shrink2(egui::vec2(3.0, 4.0)),
        4.0,
        Stroke::new(1.5, Color32::WHITE),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        count,
        bold(12.6),
        Color32::WHITE,
    );
    response
}

/// A row's menu button: three painted dots (Inter may lack ⋮), named `name`.
pub fn more_button(ui: &mut Ui, p: &Palette, name: &str) -> egui::Response {
    let (rect, response) = painted_button(ui, egui::vec2(24.0, 24.0));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(name);
    let painter = ui.painter();
    if response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 4.0, p.info_bg);
    }
    for y in [-5.0, 0.0, 5.0] {
        painter.circle_filled(rect.center() + egui::vec2(0.0, y), 1.5, p.muted);
    }
    response
}

/// A tab's close button: a painted cross, named `name`, drawn only while `shown` (the pointer
/// is over its tab) or while it is focused, so it stays out of the way; red under the pointer.
pub fn close_button(ui: &mut Ui, p: &Palette, name: &str, shown: bool) -> egui::Response {
    let (rect, response) = painted_button(ui, egui::vec2(16.0, 16.0));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    let response = response.on_hover_text(name);
    if !shown && !response.has_focus() {
        return response;
    }
    let color = if !ui.is_enabled() {
        p.border
    } else if response.hovered() || response.has_focus() {
        p.due
    } else {
        p.muted
    };
    let painter = ui.painter();
    if ui.is_enabled() && response.hovered() {
        painter.rect_filled(rect, 3.0, p.border.gamma_multiply(0.5));
    }
    let stroke = Stroke::new(1.5, color);
    let c = rect.center();
    painter.line_segment(
        [c + egui::vec2(-3.5, -3.5), c + egui::vec2(3.5, 3.5)],
        stroke,
    );
    painter.line_segment(
        [c + egui::vec2(-3.5, 3.5), c + egui::vec2(3.5, -3.5)],
        stroke,
    );
    response
}

/// A spinner of `size` px in `color`, named `name` for assistive technology.
pub fn spinner(ui: &mut Ui, size: f32, color: Color32, name: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, name));
    egui::Spinner::new().color(color).paint_at(ui, rect);
    response
}

/// The tab strip's `+` button, painted like `close_button`, named "Open a file", with `hover` as
/// its hover text.
pub fn add_button(ui: &mut Ui, p: &Palette, hover: &str) -> egui::Response {
    let (rect, response) = painted_button(ui, egui::vec2(24.0, 24.0));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Open a file")
    });
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hover);
    let painter = ui.painter();
    if response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 4.0, p.info_bg);
    }
    let stroke = Stroke::new(1.5, p.muted);
    let c = rect.center();
    painter.line_segment(
        [c + egui::vec2(-6.0, 0.0), c + egui::vec2(6.0, 0.0)],
        stroke,
    );
    painter.line_segment(
        [c + egui::vec2(0.0, -6.0), c + egui::vec2(0.0, 6.0)],
        stroke,
    );
    response
}

/// `width`, or what the window leaves for it if that is less, with 8 px kept free on each side.
pub fn fit_width(ctx: &egui::Context, width: f32) -> f32 {
    width.min(ctx.content_rect().width() - 16.0).max(0.0)
}

/// The frame of the app's dialogs; the dark theme adds a border.
pub fn dialog_frame(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.dialog_bg)
        .stroke(Stroke::new(1.0, p.dialog_border))
        .corner_radius(8.0)
        .inner_margin(24.0)
        .shadow(egui::Shadow {
            offset: [0, 4],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(51),
        })
}

/// A dialog in the dialog frame: `width` wide, or as wide as the window leaves room for, and as
/// tall as its contents, or as the window leaves room for, where it scrolls. The one place that
/// builds a dialog; `id` names it. Returns what `Modal::show` does: its inner value is the
/// contents', and `should_close` tells that Escape or a click on the backdrop asked to close it.
pub fn dialog<R>(
    ctx: &egui::Context,
    p: &Palette,
    id: &'static str,
    width: f32,
    contents: impl FnOnce(&mut Ui) -> R,
) -> egui::ModalResponse<R> {
    let frame = dialog_frame(p);
    let margins = frame.total_margin().sum();
    let width = fit_width(ctx, width + margins.x) - margins.x;
    // 8 px stay free above and below. A scroll area in a modal takes its height from the modal's
    // previous size, so the limit is set on the ui it stands in.
    let height = (ctx.content_rect().height() - margins.y - 16.0).max(0.0);
    egui::Modal::new(egui::Id::unique(id))
        .frame(frame)
        .backdrop_color(BACKDROP)
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.set_max_height(height);
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let inner = contents(ui);
                    // Last, so the focused widget's rect is this frame's.
                    scroll_to_focus(ui);
                    inner
                })
                .inner
        })
}

/// Scrolls the dialog to the widget with the keyboard focus when it has just got it, so Tab never
/// leaves it out of sight, and when the dialog's visible part becomes lower, as when a phone's
/// keyboard opens; egui does neither. Only widgets of the dialog's own layer count: the entries of
/// a popup stand in the popup's.
fn scroll_to_focus(ui: &Ui) {
    let key = ui.layer_id().id.with("focused");
    // The visible part, not the window: the scroll area follows the window a frame or two later.
    let now = (ui.memory(|m| m.focused()), ui.clip_rect().height());
    // What the last frame saw, and what the last scroll was for.
    let [last, done] = ui
        .data(|d| d.get_temp::<[(Option<egui::Id>, f32); 2]>(key))
        .unwrap_or_default();
    // A scroll asked for while the dialog still moves adds to the next one and overshoots.
    let settled = last == now;
    ui.data_mut(|d| d.insert_temp(key, [now, if settled { now } else { done }]));
    if !settled {
        ui.ctx().request_repaint();
        return;
    }
    if done.0 == now.0 && now.1 >= done.1 {
        return;
    }
    let widget = now.0.and_then(|id| ui.ctx().read_response(id));
    if let Some(widget) = widget.filter(|w| w.layer_id == ui.layer_id()) {
        ui.scroll_to_rect(widget.rect, None);
    }
}

/// A question in the dialog frame: `title` in bold, `text` below it, then the buttons `buttons`
/// adds, laid out from the right, so the main answer goes first. Returns whether Escape or a click
/// on the backdrop asked to close it.
pub fn question(
    ctx: &egui::Context,
    p: &Palette,
    id: &'static str,
    title: &str,
    text: &str,
    buttons: impl FnOnce(&mut Ui),
) -> bool {
    dialog(ctx, p, id, 360.0, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(egui::RichText::new(title).font(bold(17.5)).color(p.text));
        ui.label(egui::RichText::new(text).size(13.3).color(p.muted));
        ui.add_space(16.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            buttons(ui);
        });
    })
    .should_close()
}

/// A single-line input with `pad_y` above and below the text, at least `TOUCH` high where the
/// targets are on, and a `focus` border with a soft glow while focused.
pub fn text_input(
    ui: &mut Ui,
    p: &Palette,
    text: &mut String,
    hint: &str,
    pad_y: i8,
    focus: Color32,
) -> egui::Response {
    field(ui, p, text, hint, pad_y, focus, false)
}

fn field(
    ui: &mut Ui,
    p: &Palette,
    text: &mut String,
    hint: &str,
    pad_y: i8,
    focus: Color32,
    password: bool,
) -> egui::Response {
    let touch = touch(ui);
    let response = ui
        .scope(|ui| {
            let visuals = ui.visuals_mut();
            visuals.selection.stroke = Stroke::new(1.0, focus);
            let widgets = &mut visuals.widgets;
            for state in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
            ] {
                state.bg_stroke = Stroke::new(1.0, p.input_border);
                state.corner_radius = 6.0.into();
                state.expansion = 0.0;
            }
            let mut field = egui::TextEdit::singleline(text)
                .password(password)
                .hint_text(hint)
                .font(FontId::proportional(13.3))
                .margin(egui::Margin::symmetric(12, pad_y))
                .background_color(p.input_bg)
                .desired_width(ui.available_width());
            if touch {
                field = field
                    .min_size(egui::vec2(0.0, TOUCH))
                    .align(egui::Align2::LEFT_CENTER);
            }
            ui.add(field)
        })
        .inner;
    field_menu(ui, &response);
    if response.has_focus() {
        let glow = Color32::from_rgba_unmultiplied(focus.r(), focus.g(), focus.b(), 77);
        ui.painter().rect_stroke(
            response.rect,
            6.0,
            Stroke::new(3.0, glow),
            egui::StrokeKind::Outside,
        );
    }
    response
}

/// A text field under its title, which also names it to assistive technology.
pub fn titled_input(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    text: &mut String,
    hint: &str,
) -> egui::Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(RichText::new(title).size(12.6).color(p.text));
        let input = text_input(ui, p, text, hint, 10, p.focus);
        let enabled = input.enabled();
        input.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(enabled, "", text.as_str(), hint);
            info.label = Some(title.to_owned());
            info
        });
        input
    })
    .inner
}

/// `titled_input` for a secret: masked, and its value stays out of the accessibility tree.
pub fn titled_secret(ui: &mut Ui, p: &Palette, title: &str, text: &mut String) -> egui::Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(RichText::new(title).size(12.6).color(p.text));
        let input = field(ui, p, text, "", 10, p.focus, true);
        let enabled = input.enabled();
        input.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(enabled, "", "", "");
            info.label = Some(title.to_owned());
            info
        });
        // `widget_info` knows plain text fields only.
        ui.ctx().accesskit_node_builder(input.id, |node| {
            node.set_role(egui::accesskit::Role::PasswordInput);
        });
        input
    })
    .inner
}

/// Cut, Copy and Paste for the text field `response`, on a right click or a long press. Every text
/// field calls it, right after it is shown and before anything looks at its focus.
pub fn field_menu(ui: &Ui, response: &egui::Response) {
    let ctx = ui.ctx();
    let id = response.id;
    let selection_key = id.with("selection");
    let selection = || TextEditState::load(ctx, id).and_then(|state| state.cursor.char_range());
    // An id of its own: a date field's calendar has the response's popup id.
    let menu_id = id.with("menu");
    let open = egui::Popup::is_id_open(ctx, menu_id);
    // The press that opens the menu collapses the selection, and so does a click on an entry,
    // which takes the focus off the field.
    if response.secondary_clicked() || (open && !response.has_focus()) {
        let kept = ui.data(|d| d.get_temp::<CCursorRange>(selection_key));
        if let Some(range) = kept.filter(|range| !range.is_empty())
            && let Some(mut state) = TextEditState::load(ctx, id)
        {
            state.cursor.set_char_range(Some(range));
            state.store(ctx, id);
        }
    } else if !open
        && !response.is_pointer_button_down_on()
        && let Some(range) = selection()
    {
        ui.data_mut(|d| d.insert_temp(selection_key, range));
    }
    let menu = egui::Popup::context_menu(response).id(menu_id);
    let menu = menu.show(|ui| {
        // The entries' names are narrower than a finger.
        ui.set_min_width(ui.spacing().interact_size.x);
        let selected = selection().is_some_and(|range| !range.is_empty());
        for (name, command) in [
            ("Cut", egui::ViewportCommand::RequestCut),
            ("Copy", egui::ViewportCommand::RequestCopy),
        ] {
            if ui.add_enabled(selected, egui::Button::new(name)).clicked() {
                ui.ctx().send_viewport_cmd(command);
                ui.close();
            }
        }
        if ui.button("Paste").clicked() {
            clipboard::request_paste(ui.ctx());
            ui.close();
        }
    });
    let Some(menu) = menu else {
        return;
    };
    // As a sublayer the menu stays above a dialog; a field of the page is below it already.
    if menu.response.layer_id.order == ui.layer_id().order {
        ctx.set_sublayer(ui.layer_id(), menu.response.layer_id);
    }
    // Given back in the frame that took it, the focus is never seen as lost, and the event of a
    // picked entry finds the field focused. A field clicked meanwhile keeps it; a long press takes
    // it from the field that had it, as no click has.
    let free = ctx.memory(|m| m.focused()).is_none();
    if !response.has_focus() && (free || response.secondary_clicked()) {
        response.request_focus();
    }
}

fn filled_button(ui: &mut Ui, text: &str, fill: Color32, hover: Color32) -> egui::Response {
    ui.scope(|ui| {
        // The label follows the parent's alignment, so padding, not the height floor, makes it tall.
        let row = ui.fonts_mut(|f| f.row_height(&FontId::proportional(12.6)));
        let padding = if touch(ui) { (TOUCH - row) / 2.0 } else { 10.0 };
        ui.spacing_mut().button_padding = egui::vec2(16.0, padding);
        let widgets = &mut ui.visuals_mut().widgets;
        for (state, fill) in [
            (&mut widgets.inactive, fill),
            (&mut widgets.hovered, hover),
            (&mut widgets.active, hover),
        ] {
            state.weak_bg_fill = fill;
            state.bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.expansion = 0.0;
            state.corner_radius = 6.0.into();
            state.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        }
        ui.button(egui::RichText::new(text).size(12.6).strong())
    })
    .inner
}

/// The palette for the theme `ui` is currently drawn with.
pub fn palette(ui: &Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

/// Inter SemiBold, for the title, headings and priorities (egui has no font weights).
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// The theme choice a config's `theme` value names; anything but `"dark"` and `"light"` follows the
/// system.
pub fn preference(name: &str) -> egui::ThemePreference {
    match name {
        "dark" => egui::ThemePreference::Dark,
        "light" => egui::ThemePreference::Light,
        _ => egui::ThemePreference::System,
    }
}

/// The config value of a theme choice (see `preference`).
pub fn preference_name(theme: egui::ThemePreference) -> &'static str {
    match theme {
        egui::ThemePreference::Dark => "dark",
        egui::ThemePreference::Light => "light",
        egui::ThemePreference::System => "system",
    }
}

/// Installs the fonts, both themes and the text sizes. Call once at startup; the choice between
/// the themes is `preference`'s.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_visuals_of(Theme::Light, visuals(Theme::Light, &LIGHT));
    ctx.set_visuals_of(Theme::Dark, visuals(Theme::Dark, &DARK));
    ctx.all_styles_mut(|style| {
        use egui::TextStyle::{Body, Button, Heading, Small};
        style.text_styles.insert(Body, FontId::proportional(14.0));
        style.text_styles.insert(Button, FontId::proportional(12.6));
        style.text_styles.insert(Small, FontId::proportional(11.9));
        style
            .text_styles
            .insert(Heading, FontId::proportional(17.5));
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    });
}

fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "Inter-Regular".into(),
        FontData::from_static(include_bytes!("../assets/fonts/Inter-Regular.otf")).into(),
    );
    fonts.font_data.insert(
        "Inter-SemiBold".into(),
        FontData::from_static(include_bytes!("../assets/fonts/Inter-SemiBold.otf")).into(),
    );
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "Inter-Regular".into());
    // The bold family falls back to the proportional fonts for glyphs Inter lacks.
    let mut bold = vec!["Inter-SemiBold".to_owned()];
    bold.extend(proportional.iter().cloned());
    fonts.families.insert(FontFamily::Name("bold".into()), bold);
    fonts
}

fn visuals(theme: Theme, p: &Palette) -> egui::Visuals {
    let mut v = match theme {
        Theme::Dark => egui::Visuals::dark(),
        Theme::Light => egui::Visuals::light(),
    };
    v.panel_fill = p.bg;
    v.override_text_color = Some(p.text);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v
}
