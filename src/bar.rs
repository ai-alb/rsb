//! The top bar: contents, open, recent books, title, percent read (html `#bar`).

use eframe::egui;

use crate::icons::{self, Icons};
use crate::theme::Colors;

/// Bar height in points.
const HEIGHT: f32 = 44.0;
/// Room kept for the percent at the right end.
const PERCENT_WIDTH: f32 = 52.0;

#[derive(Clone, Copy)]
pub enum Press {
    Contents,
    Bookmark,
    Open,
    Recents,
}

/// What the bar shows. `percent` is None while no book is open.
pub struct State<'a> {
    pub title: &'a str,
    pub percent: Option<usize>,
    pub contents_open: bool,
    pub recents_open: bool,
    pub has_book: bool,
    /// The bookmark button shows the result of the last press: Some(true) added, Some(false) not added.
    pub flash: Option<bool>,
}

pub fn show(ui: &mut egui::Ui, icons: &Icons, colors: &Colors, state: &State) -> Option<Press> {
    let mut press = None;
    let frame = egui::Frame::new().fill(colors.ui).inner_margin(egui::Margin::symmetric(8, 4));
    egui::Panel::top("bar").exact_size(HEIGHT).frame(frame).show(ui, |ui| {
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            if state.has_book && icons::button(ui, &icons.toc, "Contents (T)", state.contents_open).clicked() {
                press = Some(Press::Contents);
            }
            if state.has_book {
                let icon = match state.flash {
                    Some(true) => &icons.ok,
                    Some(false) => &icons.err,
                    None => &icons.bookmark,
                };
                if icons::button(ui, icon, "Add bookmark (M)", false).clicked() {
                    press = Some(Press::Bookmark);
                }
            }
            if icons::button(ui, &icons.open, "Open a book", false).clicked() {
                press = Some(Press::Open);
            }
            if state.has_book && icons::button(ui, &icons.recent, "Recent books (O)", state.recents_open).clicked() {
                press = Some(Press::Recents);
            }
            ui.add_space(8.0);
            let room = (ui.available_width() - PERCENT_WIDTH).max(0.0);
            let title = egui::RichText::new(state.title).color(colors.fg).size(16.0);
            ui.allocate_ui_with_layout(egui::vec2(room, HEIGHT - 8.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(title).truncate());
            });
            if let Some(p) = state.percent {
                ui.label(egui::RichText::new(format!("{p}%")).color(colors.fg).size(16.0));
            }
        });
    });
    press
}
