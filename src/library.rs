//! The library: the start page, also shown over the open book by its bar button. Big covers in a grid, the Open
//! button at the bottom, no top bar (user 2026-12-13; differs from the html `#hello`).

use std::sync::Arc;

use eframe::egui::{self, Stroke, StrokeKind};

use crate::icons::Icons;
use crate::recents::{self, Action, Panel};
use crate::theme::{self, Colors};
use crate::widgets;

/// Cover box in points.
const COVER: egui::Vec2 = egui::vec2(160.0, 240.0);
/// Space between cards.
const GAP: f32 = 22.0;
/// Text sizes under a cover, and the space above and between them.
const TITLE: f32 = 13.0 * theme::ZOOM;
const DETAIL: f32 = 11.0 * theme::ZOOM;
const UNDER: f32 = 8.0;
const BETWEEN: f32 = 2.0;
/// Bottom button width; margins of the bottom part and the space between the help and the buttons.
const BUTTON: f32 = 170.0 * theme::ZOOM;
const SIDE: f32 = 8.0;
const EDGE: f32 = 10.0;
const BETWEEN_PARTS: f32 = 8.0;

/// `reading`: a book is open behind the library.
pub fn show(panel: &mut Panel, ui: &mut egui::Ui, icons: &Icons, colors: &Colors, reading: Option<&str>) -> Option<Action> {
    let mut action = None;
    // The bottom part first: the grid takes what is left.
    let help = hint(ui, ui.available_width() - 2.0 * SIDE, colors);
    let pad = egui::vec2(12.0, 10.0) * theme::ZOOM;
    let font = widgets::font(16.0 * theme::ZOOM);
    let tall = help.size().y + BETWEEN_PARTS + line_height(font.size) + 2.0 * pad.y + 2.0 * EDGE;
    let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(SIDE as i8, EDGE as i8));
    egui::Panel::bottom("library actions").exact_size(tall).frame(frame).show_separator_line(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), help.size().y), egui::Sense::hover());
        ui.painter().galley(rect.center_top(), help, colors.fg);
        ui.add_space(BETWEEN_PARTS);
        let gap = 12.0;
        let count = if reading.is_some() { 2.0 } else { 1.0 };
        let width = BUTTON.min((ui.available_width() - gap) / count);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let left = ((ui.available_width() - width * count - gap * (count - 1.0)) / 2.0).max(0.0);
            ui.add_space(left);
            let press = |ui: &mut egui::Ui, label: &str| {
                let ink = colors.fg.gamma_multiply(0.9);
                widgets::button(ui, label, font.clone(), pad, 8.0 * theme::ZOOM, Some(width), colors.ui, colors.line, ink).clicked()
            };
            if reading.is_some() && press(ui, "Back to book") {
                action = Some(Action::Back);
            }
            if press(ui, "Open an EPUB") {
                action = Some(Action::Pick);
            }
        });
    });
    if let Some(a) = grid(panel, ui, icons, colors, reading) {
        action = Some(a);
    }
    action
}

fn line_height(size: f32) -> f32 {
    (size * 1.35).round()
}

/// The covers, centred both ways while they fit, scrolling when they do not.
fn grid(panel: &mut Panel, ui: &mut egui::Ui, icons: &Icons, colors: &Colors, reading: Option<&str>) -> Option<Action> {
    let mut action = None;
    let Panel { list, covers, confirm, .. } = panel;
    egui::ScrollArea::vertical().id_salt("library").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let view = ui.clip_rect().height();
        if list.is_empty() {
            ui.add_space((view / 2.0 - 20.0).max(16.0));
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new("No books yet").font(widgets::font(16.0 * theme::ZOOM)).color(colors.fg.gamma_multiply(0.6)));
            });
            return;
        }
        let fit = ((ui.available_width() - 2.0 * GAP + GAP) / (COVER.x + GAP)).floor().max(1.0) as usize;
        let columns = fit.min(list.len());
        let wide = columns as f32 * COVER.x + (columns - 1) as f32 * GAP;
        let margin = ((ui.available_width() - wide) / 2.0).max(0.0);
        let card = COVER.y + UNDER + 2.0 * line_height(TITLE) + BETWEEN + line_height(DETAIL);
        let rows = list.len().div_ceil(columns);
        let clear = GAP + line_height(12.0 * theme::ZOOM) + 8.0 * theme::ZOOM;
        let tall = rows as f32 * card + (rows - 1) as f32 * GAP + clear;
        ui.add_space(((view - tall) / 2.0).max(16.0));
        for (row, books) in list.chunks(columns).enumerate() {
            if row > 0 {
                ui.add_space(GAP);
            }
            let (line, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), card), egui::Sense::hover());
            if !ui.is_rect_visible(line) {
                continue;
            }
            for (column, book) in books.iter().enumerate() {
                let corner = egui::pos2(line.left() + margin + column as f32 * (COVER.x + GAP), line.top());
                let cell = egui::Rect::from_min_size(corner, egui::vec2(COVER.x, card));
                let response = ui.interact(cell, ui.scope_id().with(("library", book.path.as_str())), egui::Sense::click());
                let over = ui.rect_contains_pointer(cell);
                let room = egui::Rect::from_min_size(corner, COVER);
                let name = if book.title.is_empty() { &book.path } else { &book.title };
                // The picture stands on the bottom of its box, so that the titles line up.
                let art = match recents::cover(covers, ui.ctx(), book, true) {
                    Some(t) => {
                        let size = t.resolution_vec2();
                        let shown = size * (COVER.x / size.x).min(COVER.y / size.y);
                        let art = egui::Rect::from_min_size(egui::pos2(room.center().x - shown.x / 2.0, room.bottom() - shown.y), shown);
                        egui::Image::from_texture(egui::load::SizedTexture::new(t.id(), shown)).paint_at(ui, art);
                        art
                    }
                    None => {
                        ui.painter().rect(room, 4.0, colors.ui, Stroke::new(1.0, colors.line), StrokeKind::Inside);
                        let label = widgets::text(ui, name, widgets::bold(TITLE), COVER.x - 20.0, 6);
                        ui.painter().galley(room.center() - label.size() / 2.0, label, colors.fg);
                        room
                    }
                };
                if over {
                    ui.painter().rect_stroke(art.expand(3.0), 4.0, Stroke::new(2.0, theme::ACCENT), StrokeKind::Outside);
                }
                let title = widgets::text(ui, name, widgets::bold(TITLE), COVER.x, 2);
                let open_now = if reading == Some(book.path.as_str()) { " \u{00B7} open now" } else { "" };
                let detail = format!("{}% \u{00B7} {}{open_now}", book.percent, book.opened);
                let detail = widgets::text(ui, &detail, widgets::font(DETAIL), COVER.x, 1);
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
        ui.add_space(GAP);
        ui.horizontal(|ui| {
            ui.add_space(margin);
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(a) = recents::clear_all(ui, confirm, colors, theme::ZOOM, colors.line) {
                action = Some(a);
            }
        });
        ui.add_space(8.0);
    });
    action
}

/// The key help above the buttons, keys in bold, centred. Only keys the app has.
fn hint(ui: &egui::Ui, width: f32, colors: &Colors) -> Arc<egui::Galley> {
    let ink = colors.fg.gamma_multiply(0.55);
    let size = 12.0 * theme::ZOOM;
    let mut job = egui::text::LayoutJob::default();
    let parts = [
        ("Drop a file anywhere to open it. In a book: ", false),
        ("T", true),
        (" contents, ", false),
        ("M", true),
        (" bookmark here (again removes), ", false),
        ("B", true),
        (" back, ", false),
        ("O", true),
        (" recent books, ", false),
        ("F", true),
        (" fullscreen, ", false),
        ("Q", true),
        (" quit, ", false),
        ("Ctrl", true),
        (" + wheel page size.", false),
    ];
    for (part, strong) in parts {
        let font_id = if strong { widgets::bold(size) } else { widgets::font(size) };
        job.append(part, 0.0, egui::TextFormat { font_id, color: ink, line_height: Some(size * 1.5), ..Default::default() });
    }
    job.wrap.max_width = width.min(720.0);
    job.halign = egui::Align::Center;
    ui.painter().layout_job(job)
}
