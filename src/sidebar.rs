//! The left panel: the contents list with a filter (html `#toc`, tab Contents).

use eframe::egui;

use crate::epub::Book;
use crate::theme::Colors;

/// Panel width at the start, and its limits, in points.
const WIDTH: f32 = 300.0;
const WIDTH_MIN: f32 = 160.0;
const WIDTH_MAX: f32 = 700.0;
/// Indent per nesting level.
const INDENT: f32 = 14.0;

#[derive(Default)]
pub struct Sidebar {
    pub open: bool,
    filter: String,
    /// Scroll the current entry into view once (set when the panel opens).
    center: bool,
    /// Where the panel was last drawn.
    rect: Option<egui::Rect>,
}

impl Sidebar {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.center = self.open;
    }

    /// Esc: clears the filter first, then closes the panel. False when the panel was not open.
    pub fn escape(&mut self) -> bool {
        if !self.open {
            return false;
        }
        if self.filter.is_empty() {
            self.open = false;
        } else {
            self.filter.clear();
        }
        true
    }

    /// Entry of the contents that holds block `top`: the one pointing furthest down at or above it, the first of equals.
    fn current(book: &Book, top: usize) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (i, e) in book.toc.iter().enumerate() {
            if e.block <= top && best.is_none_or(|b| e.block > book.toc[b].block) {
                best = Some(i);
            }
        }
        best
    }

    /// Shows the panel. Returns the block of the entry clicked.
    pub fn show(&mut self, ui: &mut egui::Ui, book: &Book, top: usize, colors: &Colors) -> Option<usize> {
        if !self.open {
            self.rect = None;
            return None;
        }
        let mut go = None;
        let current = Self::current(book, top);
        let frame = egui::Frame::new().fill(colors.ui).inner_margin(egui::Margin::same(8));
        let Sidebar { filter, center, .. } = self;
        let out = egui::Panel::left("contents").resizable(true).default_size(WIDTH).size_range(WIDTH_MIN..=WIDTH_MAX).frame(frame).show(ui, |ui| {
            ui.add(egui::TextEdit::singleline(&mut *filter).hint_text("Filter chapters").desired_width(f32::INFINITY));
            ui.add_space(6.0);
            let words: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
            if book.toc.is_empty() {
                ui.label("This book has no contents list.");
            }
            let mut shown = 0;
            egui::ScrollArea::vertical().id_salt("contents list").auto_shrink([false, false]).show(ui, |ui| {
                for (i, entry) in book.toc.iter().enumerate() {
                    let lower = entry.title.to_lowercase();
                    if !words.iter().all(|w| lower.contains(w.as_str())) {
                        continue;
                    }
                    shown += 1;
                    let is_current = current == Some(i);
                    ui.horizontal(|ui| {
                        ui.add_space(INDENT * entry.level as f32);
                        let response = ui.selectable_label(is_current, egui::RichText::new(&entry.title).color(colors.fg));
                        if is_current && *center {
                            response.scroll_to_me(Some(egui::Align::Center));
                        }
                        if response.clicked() {
                            go = Some(entry.block);
                        }
                    });
                }
            });
            if shown == 0 && !book.toc.is_empty() {
                ui.label("No chapters match.");
            }
            *center = false;
        });
        self.rect = Some(out.response.rect);
        go
    }

    /// The pointer is over the panel: the wheel belongs to it, not to the book.
    pub fn hovered(&self, ctx: &egui::Context) -> bool {
        self.rect.is_some_and(|r| ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| r.contains(p))))
    }
}
