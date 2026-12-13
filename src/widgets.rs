//! Controls drawn as the old html's CSS draws them: text in the interface font, outlined buttons, the close box.

use std::sync::Arc;

use eframe::egui::{self, Color32, Stroke, StrokeKind};

use crate::icons::Icons;
use crate::theme::{self, Colors};

/// Interface font (html `system-ui`: Segoe UI).
pub fn font(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("ui".into()))
}

/// Interface font, semibold.
pub fn bold(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("uib".into()))
}

/// Text wrapped to `width`, cut with an ellipsis after `rows` rows. Its colour is chosen when painted.
pub fn text(ui: &egui::Ui, text: &str, font: egui::FontId, width: f32, rows: usize) -> Arc<egui::Galley> {
    let height = (font.size * 1.35).round();
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, Color32::PLACEHOLDER, width.max(1.0));
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = rows == 1;
    for section in &mut job.sections {
        section.format.line_height = Some(height);
    }
    ui.painter().layout_job(job)
}

/// An outlined button (border `edge`, turning to the accent colour under the pointer).
/// `width`: None fits the text.
#[allow(clippy::too_many_arguments)]
pub fn button(ui: &mut egui::Ui, label: &str, font: egui::FontId, pad: egui::Vec2, radius: f32, width: Option<f32>, fill: Color32, edge: Color32, ink: Color32) -> egui::Response {
    button_hot(ui, label, font, pad, radius, width, fill, edge, ink, theme::ACCENT)
}

/// A button that deletes or resets something: red under the pointer (user 2026-12-13).
#[allow(clippy::too_many_arguments)]
pub fn danger(ui: &mut egui::Ui, label: &str, font: egui::FontId, pad: egui::Vec2, radius: f32, width: Option<f32>, fill: Color32, edge: Color32, ink: Color32) -> egui::Response {
    button_hot(ui, label, font, pad, radius, width, fill, edge, ink, theme::RED)
}

/// The outlined button; border and text turn to `hot` under the pointer.
#[allow(clippy::too_many_arguments)]
fn button_hot(ui: &mut egui::Ui, label: &str, font: egui::FontId, pad: egui::Vec2, radius: f32, width: Option<f32>, fill: Color32, edge: Color32, ink: Color32, hot: Color32) -> egui::Response {
    let room = width.unwrap_or_else(|| ui.available_width()) - 2.0 * pad.x;
    let galley = text(ui, label, font, room, 1);
    let size = egui::vec2(width.unwrap_or(galley.size().x + 2.0 * pad.x), galley.size().y + 2.0 * pad.y);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let (edge, ink) = if response.hovered() { (hot, hot) } else { (edge, ink) };
    ui.painter().rect(rect, radius, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    let at = rect.center() - galley.size() / 2.0;
    ui.painter().galley(at, galley, ink);
    response
}

/// The close box (html `.bx`, `.rx`): outlined, red with a white cross under the pointer.
pub fn close(ui: &egui::Ui, rect: egui::Rect, id: egui::Id, icons: &Icons, edge: Color32, colors: &Colors) -> egui::Response {
    let response = ui.interact(rect, id, egui::Sense::click());
    let hot = response.hovered();
    let (fill, edge, ink) = if hot { (theme::RED, theme::RED, Color32::WHITE) } else { (Color32::TRANSPARENT, edge, colors.fg) };
    let scale = rect.width() / 28.0;
    ui.painter().rect(rect, 6.0 * scale, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    crate::icons::paint(ui.painter(), &icons.close, rect.center(), 14.0 * scale, ink);
    response
}
