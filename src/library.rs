//! The library: the start page, also shown over the open book by its bar button. Covers from the top left, as a grid or a
//! list, with a size slider and a settings popup; the key help and the buttons at the bottom (user 2026-12-13; differs
//! from the html `#hello`).

use std::ops::RangeInclusive;
use std::sync::Arc;

use eframe::egui::{self, Color32, Stroke, StrokeKind};

use crate::db::{Db, Recent};
use crate::icons::Icons;
use crate::keys::{self, Action as KeyAction};
use crate::recents::{self, Action, Covers, Panel};
use crate::theme::{self, Colors};
use crate::widgets;

/// Cover box in points at size 1.0, and the range of the size slider.
const COVER: egui::Vec2 = egui::vec2(160.0, 240.0);
pub const SCALE: RangeInclusive<f32> = 0.5..=1.6;
/// Cover box of the list at size 1.0.
const LIST_COVER: egui::Vec2 = egui::vec2(40.0, 60.0);
/// Space between cards, and the margin to the window edge.
const GAP: f32 = 22.0;
/// Text sizes under a cover, and the space above and between them.
const TITLE: f32 = 13.0 * theme::ZOOM;
const DETAIL: f32 = 11.0 * theme::ZOOM;
const UNDER: f32 = 8.0;
const BETWEEN: f32 = 2.0;
/// Bottom button width, side margin of the bottom part, space above it, and the space under the buttons (user 2026-12-13: 30 px).
const BUTTON: f32 = 170.0 * theme::ZOOM;
const SIDE: f32 = 8.0;
const EDGE: f32 = 10.0;
const LIFT: f32 = 30.0;
/// Key chips: height, padding, space between two chips and between two lines.
const KEY_H: f32 = 12.0 * theme::ZOOM * 1.35 + 6.0;
const KEY_PAD: f32 = 6.0 * theme::ZOOM;
const ITEM_GAP: f32 = 16.0;
const LINE_GAP: f32 = 6.0;
/// Width of the settings popup.
const POPUP: f32 = 340.0;
const POPUP_PAD: f32 = 14.0;

/// `reading`: a book is open behind the library.
pub fn show(panel: &mut Panel, ui: &mut egui::Ui, icons: &Icons, colors: &Colors, reading: Option<&str>) -> Option<Action> {
    let mut action = None;
    // The bottom and top parts first: the covers take what is left.
    if let Some(a) = bottom(ui, colors, reading.is_some()) {
        action = Some(a);
    }
    let gear = top(panel, ui, colors);
    if let Some(a) = shelf(panel, ui, icons, colors, reading) {
        action = Some(a);
    }
    if panel.settings_open {
        if let Some(a) = settings(panel, ui, colors, gear) {
            action = Some(a);
        }
    }
    action
}

fn line_height(size: f32) -> f32 {
    (size * 1.35).round()
}

/// Text on its own lines, wrapped to `width`, cut after `rows`.
pub fn put(ui: &mut egui::Ui, text: &str, font: egui::FontId, width: f32, rows: usize, ink: Color32) {
    let galley = widgets::text(ui, text, font, width, rows);
    let (rect, _) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
    ui.painter().galley(rect.min, galley, ink);
}

/// The bar on top: Grid / List, the size slider, and the Settings button at the right end. Returns the Settings button's box.
fn top(panel: &mut Panel, ui: &mut egui::Ui, colors: &Colors) -> egui::Rect {
    let font = widgets::font(13.0 * theme::ZOOM);
    let pad = egui::vec2(10.0, 5.0) * theme::ZOOM;
    let height = line_height(13.0 * theme::ZOOM) + 2.0 * pad.y + 2.0 * EDGE;
    let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(GAP as i8, EDGE as i8));
    let mut gear = egui::Rect::NOTHING;
    egui::Panel::top("library bar").exact_size(height).frame(frame).show_separator_line(false).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0 * theme::ZOOM;
            for (label, is_grid) in [("Grid", true), ("List", false)] {
                let (fill, edge) = if panel.grid == is_grid { (theme::ACCENT.gamma_multiply(0.2), theme::ACCENT) } else { (Color32::TRANSPARENT, colors.line) };
                if widgets::button(ui, label, font.clone(), pad, 6.0 * theme::ZOOM, None, fill, edge, colors.fg).clicked() {
                    panel.grid = is_grid;
                }
            }
            ui.add_space(8.0 * theme::ZOOM);
            ui.label(egui::RichText::new("Size").font(font.clone()).color(colors.fg.gamma_multiply(0.7)));
            crate::display::slider(ui, 150.0 * theme::ZOOM, &mut panel.scale, &SCALE, 0.05);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (fill, edge) = if panel.settings_open { (theme::ACCENT.gamma_multiply(0.2), theme::ACCENT) } else { (Color32::TRANSPARENT, colors.line) };
                let response = widgets::button(ui, "Settings", font.clone(), pad, 6.0 * theme::ZOOM, None, fill, edge, colors.fg);
                gear = response.rect;
                if response.clicked() {
                    panel.settings_open = !panel.settings_open;
                    panel.armed = 0;
                }
            });
        });
    });
    gear
}

/// The covers, from the top left, scrolling when they do not fit.
fn shelf(panel: &mut Panel, ui: &mut egui::Ui, icons: &Icons, colors: &Colors, reading: Option<&str>) -> Option<Action> {
    let mut action = None;
    let Panel { list, covers, confirm, scale, grid, .. } = panel;
    let (scale, grid) = (*scale, *grid);
    egui::ScrollArea::vertical().id_salt("library").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        if list.is_empty() {
            let view = ui.clip_rect().height();
            ui.add_space((view / 2.0 - 20.0).max(16.0));
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new("No books yet").font(widgets::font(16.0 * theme::ZOOM)).color(colors.fg.gamma_multiply(0.6)));
            });
            return;
        }
        ui.add_space(GAP);
        let found = if grid { cards(list, covers, scale, ui, icons, colors, reading) } else { rows(list, covers, scale, ui, icons, colors, reading) };
        if found.is_some() {
            action = found;
        }
        ui.add_space(GAP);
        ui.horizontal(|ui| {
            ui.add_space(GAP);
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(a) = recents::clear_all(ui, confirm, colors, theme::ZOOM, colors.line) {
                action = Some(a);
            }
        });
        ui.add_space(8.0);
    });
    action
}

/// Big covers in a grid, row after row from the top left.
fn cards(list: &[Recent], covers: &mut Covers, scale: f32, ui: &mut egui::Ui, icons: &Icons, colors: &Colors, reading: Option<&str>) -> Option<Action> {
    let mut action = None;
    let cover = COVER * scale;
    let columns = (((ui.available_width() - GAP) / (cover.x + GAP)).floor().max(1.0)) as usize;
    let card = cover.y + UNDER + 2.0 * line_height(TITLE) + BETWEEN + line_height(DETAIL);
    for (row, books) in list.chunks(columns).enumerate() {
        if row > 0 {
            ui.add_space(GAP);
        }
        let (line, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), card), egui::Sense::hover());
        if !ui.is_rect_visible(line) {
            continue;
        }
        for (column, book) in books.iter().enumerate() {
            let corner = egui::pos2(line.left() + GAP + column as f32 * (cover.x + GAP), line.top());
            let cell = egui::Rect::from_min_size(corner, egui::vec2(cover.x, card));
            let response = ui.interact(cell, ui.scope_id().with(("library", book.path.as_str())), egui::Sense::click());
            let over = ui.rect_contains_pointer(cell);
            let room = egui::Rect::from_min_size(corner, cover);
            let name = if book.title.is_empty() { &book.path } else { &book.title };
            // The picture stands on the bottom of its box, so that the titles line up.
            let art = match recents::cover(covers, ui.ctx(), book, true) {
                Some(t) => {
                    let size = t.resolution_vec2();
                    let shown = size * (cover.x / size.x).min(cover.y / size.y);
                    let art = egui::Rect::from_min_size(egui::pos2(room.center().x - shown.x / 2.0, room.bottom() - shown.y), shown);
                    egui::Image::from_texture(egui::load::SizedTexture::new(t.id(), shown)).paint_at(ui, art);
                    art
                }
                None => {
                    ui.painter().rect(room, 4.0, colors.ui, Stroke::new(1.0, colors.line), StrokeKind::Inside);
                    let label = widgets::text(ui, name, widgets::bold(TITLE), (cover.x - 20.0).max(20.0), 6);
                    ui.painter().galley(room.center() - label.size() / 2.0, label, colors.fg);
                    room
                }
            };
            if over {
                ui.painter().rect_stroke(art.expand(3.0), 4.0, Stroke::new(2.0, theme::ACCENT), StrokeKind::Outside);
            }
            let title = widgets::text(ui, name, widgets::bold(TITLE), cover.x, 2);
            let open_now = if reading == Some(book.path.as_str()) { " \u{00B7} open now" } else { "" };
            let detail = format!("{}% \u{00B7} {}{open_now}", book.percent, book.opened);
            let detail = widgets::text(ui, &detail, widgets::font(DETAIL), cover.x, 1);
            let y = room.bottom() + UNDER;
            let below = y + title.size().y + BETWEEN;
            ui.painter().galley(egui::pos2(corner.x, y), title, colors.fg);
            ui.painter().galley(egui::pos2(corner.x, below), detail, colors.fg.gamma_multiply(0.65));
            if response.on_hover_text(&book.path).clicked() {
                action = Some(Action::Open(book.path.clone()));
            }
            // The close box lies on the cover, only under the pointer. Made after the card, so it gets the click.
            if over {
                let size = 28.0 * theme::ZOOM;
                let cross = egui::Rect::from_min_size(egui::pos2(art.right() - size - 4.0, art.top() + 4.0), egui::Vec2::splat(size));
                ui.painter().rect_filled(cross, 6.0 * theme::ZOOM, colors.ui);
                let id = ui.scope_id().with(("library forget", book.path.as_str()));
                if widgets::close(ui, cross, id, icons, colors.border, colors).on_hover_text("Remove from the list").clicked() {
                    action = Some(Action::Forget(book.path.clone()));
                }
            }
        }
    }
    action
}

/// One row per book: small cover, title, percent and date.
fn rows(list: &[Recent], covers: &mut Covers, scale: f32, ui: &mut egui::Ui, icons: &Icons, colors: &Colors, reading: Option<&str>) -> Option<Action> {
    let mut action = None;
    let thumb = LIST_COVER * scale;
    let pad = egui::vec2(10.0, 8.0);
    let height = thumb.y + 2.0 * pad.y;
    let close_size = 28.0 * theme::ZOOM;
    for book in list {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::hover());
        if !ui.is_rect_visible(rect) {
            continue;
        }
        let row = egui::Rect::from_min_max(egui::pos2(rect.left() + GAP, rect.top()), egui::pos2(rect.right() - GAP, rect.bottom()));
        let body = egui::Rect::from_min_max(row.min, egui::pos2((row.right() - close_size - 6.0).max(row.left() + 1.0), row.bottom()));
        let response = ui.interact(body, ui.scope_id().with(("library row", book.path.as_str())), egui::Sense::click());
        let over = ui.rect_contains_pointer(row);
        if over {
            ui.painter().rect(row, 6.0 * theme::ZOOM, Color32::TRANSPARENT, Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
        }
        let room = egui::Rect::from_min_size(egui::pos2(row.left() + pad.x, row.top() + pad.y), thumb);
        match recents::cover(covers, ui.ctx(), book, true) {
            Some(t) => {
                let size = t.resolution_vec2();
                let shown = size * (thumb.x / size.x).min(thumb.y / size.y);
                egui::Image::from_texture(egui::load::SizedTexture::new(t.id(), shown)).paint_at(ui, egui::Rect::from_center_size(room.center(), shown));
            }
            None => {
                ui.painter().rect(room, 3.0, colors.ui, Stroke::new(1.0, colors.line), StrokeKind::Inside);
            }
        }
        let name = if book.title.is_empty() { &book.path } else { &book.title };
        let left = room.right() + 14.0;
        let wide = (body.right() - left - pad.x).max(40.0);
        let open_now = if reading == Some(book.path.as_str()) { " \u{00B7} open now" } else { "" };
        let title = widgets::text(ui, name, widgets::bold(14.0 * theme::ZOOM), wide, 1);
        let detail = format!("{}% \u{00B7} opened {}{open_now}", book.percent, book.opened);
        let detail = widgets::text(ui, &detail, widgets::font(DETAIL), wide, 1);
        let y = row.center().y - (title.size().y + detail.size().y + 2.0) / 2.0;
        let below = y + title.size().y + 2.0;
        ui.painter().galley(egui::pos2(left, y), title, colors.fg);
        ui.painter().galley(egui::pos2(left, below), detail, colors.fg.gamma_multiply(0.65));
        if response.on_hover_text(&book.path).clicked() {
            action = Some(Action::Open(book.path.clone()));
        }
        if over {
            let cross = egui::Rect::from_center_size(egui::pos2(row.right() - close_size / 2.0 - 4.0, row.center().y), egui::Vec2::splat(close_size));
            let id = ui.scope_id().with(("library row forget", book.path.as_str()));
            if widgets::close(ui, cross, id, icons, colors.border, colors).on_hover_text("Remove from the list").clicked() {
                action = Some(Action::Forget(book.path.clone()));
            }
        }
    }
    action
}

/// The keys the app has now (as the user set them), and what they do.
fn key_help() -> Vec<(String, &'static str)> {
    let mut list: Vec<(String, &'static str)> = [KeyAction::Contents, KeyAction::Bookmark, KeyAction::Search, KeyAction::Back, KeyAction::Recents, KeyAction::Fullscreen, KeyAction::Quit, KeyAction::Settings]
        .into_iter()
        .map(|a: KeyAction| (keys::text(keys::get(a)), a.label()))
        .collect();
    list.push(("Ctrl + wheel".to_owned(), "Page size"));
    list
}

/// One key of the help: the key and what it does.
struct Chip {
    key: Arc<egui::Galley>,
    label: Arc<egui::Galley>,
    width: f32,
}

/// The key chips laid out in centred lines no wider than `width`, and their height.
fn chips(ui: &egui::Ui, width: f32) -> (Vec<Vec<Chip>>, f32) {
    let size = 12.0 * theme::ZOOM;
    let mut lines: Vec<Vec<Chip>> = vec![Vec::new()];
    let mut used = 0.0;
    for (key, label) in key_help() {
        let key = widgets::text(ui, &key, widgets::bold(size), width, 1);
        let label = widgets::text(ui, label, widgets::font(size), width, 1);
        let wide = key.size().x + 2.0 * KEY_PAD + 5.0 + label.size().x;
        if used > 0.0 && used + ITEM_GAP + wide > width {
            lines.push(Vec::new());
            used = 0.0;
        }
        used += if used > 0.0 { ITEM_GAP + wide } else { wide };
        if let Some(line) = lines.last_mut() {
            line.push(Chip { key, label, width: wide });
        }
    }
    let count = lines.len() as f32;
    (lines, count * KEY_H + (count - 1.0) * LINE_GAP)
}

fn paint_chips(ui: &mut egui::Ui, colors: &Colors, lines: &[Vec<Chip>], height: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::hover());
    let mut y = rect.top();
    for line in lines {
        let total = line.iter().map(|c| c.width).sum::<f32>() + ITEM_GAP * (line.len() as f32 - 1.0).max(0.0);
        let mut x = rect.center().x - total / 2.0;
        for chip in line {
            let key = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(chip.key.size().x + 2.0 * KEY_PAD, KEY_H));
            ui.painter().rect(key, 4.0, colors.ui, Stroke::new(1.0, colors.line), StrokeKind::Inside);
            ui.painter().galley(key.center() - chip.key.size() / 2.0, chip.key.clone(), colors.fg);
            let at = egui::pos2(key.right() + 5.0, key.center().y - chip.label.size().y / 2.0);
            ui.painter().galley(at, chip.label.clone(), colors.fg.gamma_multiply(0.7));
            x += chip.width + ITEM_GAP;
        }
        y += KEY_H + LINE_GAP;
    }
}

/// The bottom part, top to bottom: the drop hint, the key chips, the buttons (`LIFT` above the window edge).
fn bottom(ui: &mut egui::Ui, colors: &Colors, reading: bool) -> Option<Action> {
    let mut action = None;
    let width = (ui.available_width() - 2.0 * SIDE).clamp(120.0, 720.0);
    let (lines, chips_height) = chips(ui, width);
    let hint = widgets::text(ui, "Drop an EPUB file anywhere to open it.", widgets::font(13.0 * theme::ZOOM), width, 1);
    let pad = egui::vec2(16.0, 10.0) * theme::ZOOM;
    let font = widgets::font(16.0 * theme::ZOOM);
    let buttons = line_height(16.0 * theme::ZOOM) + 2.0 * pad.y;
    let tall = EDGE + hint.size().y + 10.0 + chips_height + 18.0 + buttons + LIFT;
    let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(SIDE as i8, 0));
    egui::Panel::bottom("library actions").exact_size(tall).frame(frame).show_separator_line(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(EDGE);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), hint.size().y), egui::Sense::hover());
        ui.painter().galley(egui::pos2(rect.center().x - hint.size().x / 2.0, rect.top()), hint, colors.fg.gamma_multiply(0.7));
        ui.add_space(10.0);
        paint_chips(ui, colors, &lines, chips_height);
        ui.add_space(18.0);
        let gap = 12.0;
        let count = if reading { 2.0 } else { 1.0 };
        let wide = BUTTON.min((ui.available_width() - gap) / count);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let left = ((ui.available_width() - wide * count - gap * (count - 1.0)) / 2.0).max(0.0);
            ui.add_space(left);
            // The main button is filled with the accent colour: what leads on, in a book or without one.
            let press = |ui: &mut egui::Ui, label: &str, main: bool| {
                let (fill, edge) = if main { (theme::ACCENT.gamma_multiply(0.22), theme::ACCENT) } else { (colors.ui, colors.line) };
                widgets::button(ui, label, font.clone(), pad, 8.0 * theme::ZOOM, Some(wide), fill, edge, colors.fg.gamma_multiply(0.95)).clicked()
            };
            if reading && press(ui, "Back to book", true) {
                action = Some(Action::Back);
            }
            if press(ui, "Open an EPUB", !reading) {
                action = Some(Action::Pick);
            }
        });
    });
    action
}

/// The settings popup under the Settings button: the data folder, the stored covers, every setting.
fn settings(panel: &mut Panel, ui: &egui::Ui, colors: &Colors, gear: egui::Rect) -> Option<Action> {
    let mut action = None;
    let screen = ui.ctx().content_rect();
    let at = egui::pos2((gear.right() - POPUP).max(screen.left() + 8.0), gear.bottom() + 6.0);
    let frame = egui::Frame::new()
        .fill(colors.ui)
        .stroke(Stroke::new(1.0, colors.border))
        .corner_radius(10.0 * theme::ZOOM)
        .inner_margin(egui::Margin::same(POPUP_PAD as i8))
        .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(110) });
    let wide = POPUP - 2.0 * POPUP_PAD;
    let area = egui::Area::new(egui::Id::unique("library settings")).order(egui::Order::Foreground).fixed_pos(at).show(ui.ctx(), |ui| {
        frame.show(ui, |ui| {
            ui.set_width(wide);
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            put(ui, "Library settings", widgets::bold(14.0 * theme::ZOOM), wide, 1, colors.fg);
            ui.add_space(12.0);
            action = settings_rows(ui, &mut panel.armed, colors, wide);
        });
    });
    // A press outside the popup closes it; the Settings button toggles it.
    let pressed = ui.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None });
    if pressed.is_some_and(|p| !area.response.rect.contains(p) && !gear.contains(p)) {
        panel.settings_open = false;
        panel.armed = 0;
    }
    action
}

/// The rows of the library settings, in the popup and in the settings window: the data folder, the cover cache, the
/// reset. `armed`: the button that waits for its second press (1 covers, 2 reset; the settings window uses 3 for its
/// key reset), one at a time.
pub fn settings_rows(ui: &mut egui::Ui, armed: &mut u8, colors: &Colors, wide: f32) -> Option<Action> {
    let mut action = None;
    let small = widgets::font(12.0 * theme::ZOOM);
    let muted = colors.fg.gamma_multiply(0.65);
    let pad = egui::vec2(10.0, 7.0) * theme::ZOOM;
    let radius = 8.0 * theme::ZOOM;
    put(ui, "Data folder: books, reading positions, bookmarks, covers, settings.", small.clone(), wide, 2, muted);
    ui.add_space(4.0);
    put(ui, &Db::folder().to_string_lossy(), small.clone(), wide, 3, colors.fg.gamma_multiply(0.9));
    ui.add_space(8.0);
    if widgets::button(ui, "Open data folder", small.clone(), pad, radius, Some(wide), Color32::TRANSPARENT, colors.border, colors.fg).clicked() {
        action = Some(Action::OpenFolder);
    }
    ui.add_space(12.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(wide, 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, colors.sep);
    ui.add_space(12.0);
    for (mark, label, again, note) in [
        (1, "Delete cover cache", "Press again to delete the covers", "Covers are made again when a book is opened."),
        (2, "Reset all settings", "Press again to reset all settings", "Text size, display, panel width and library view go back to their defaults. Books, positions and keys stay."),
    ] {
        let waiting = *armed == mark;
        let edge = if waiting { theme::RED } else { colors.border };
        let text = if waiting { again } else { label };
        if widgets::danger(ui, text, small.clone(), pad, radius, Some(wide), Color32::TRANSPARENT, edge, colors.fg).clicked() {
            if waiting {
                action = Some(if mark == 1 { Action::ClearCovers } else { Action::ResetSettings });
                *armed = 0;
            } else {
                *armed = mark;
            }
        }
        ui.add_space(4.0);
        put(ui, note, widgets::font(11.0 * theme::ZOOM), wide, 3, muted);
        ui.add_space(12.0);
    }
    action
}
