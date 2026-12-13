//! The left panel: tabs Contents (with a filter) and Bookmarks (html `#toc`).

use eframe::egui;

use crate::db::Bookmark;
use crate::epub::Book;
use crate::theme::Colors;

/// Panel width at the start, and its limits, in points.
const WIDTH: f32 = 300.0;
const WIDTH_MIN: f32 = 160.0;
const WIDTH_MAX: f32 = 700.0;
/// Indent per nesting level.
const INDENT: f32 = 14.0;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab {
    #[default]
    Contents,
    Bookmarks,
}

/// What the user did in the panel.
pub enum Action {
    /// A contents entry: jump to this block.
    Go(usize),
    /// A bookmark, by index in the list given to `show`.
    GoBookmark(usize),
    DeleteBookmark(i64),
    ClearBookmarks,
}

#[derive(Default)]
pub struct Sidebar {
    pub open: bool,
    tab: Tab,
    filter: String,
    /// Scroll the current entry into view once (set when the panel opens).
    center: bool,
    /// "Remove all bookmarks" was pressed once and waits for a second press.
    confirm: bool,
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
        if self.filter.is_empty() || self.tab != Tab::Contents {
            self.open = false;
        } else {
            self.filter.clear();
        }
        true
    }

    /// Entry of the contents that holds block `top`: the one pointing furthest down at or above it, the first of equals.
    pub fn current(book: &Book, top: usize) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (i, e) in book.toc.iter().enumerate() {
            if e.block <= top && best.is_none_or(|b| e.block > book.toc[b].block) {
                best = Some(i);
            }
        }
        best
    }

    /// Shows the panel. Returns what was clicked.
    pub fn show(&mut self, ui: &mut egui::Ui, book: &Book, top: usize, marks: &[Bookmark], colors: &Colors) -> Option<Action> {
        if !self.open {
            self.rect = None;
            return None;
        }
        let mut act = None;
        let current = Self::current(book, top);
        let frame = egui::Frame::new().fill(colors.ui).inner_margin(egui::Margin::same(8));
        let Sidebar { tab, filter, center, confirm, .. } = self;
        let out = egui::Panel::left("contents").resizable(true).default_size(WIDTH).size_range(WIDTH_MIN..=WIDTH_MAX).frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                let before = *tab;
                ui.selectable_value(tab, Tab::Contents, "Contents");
                let label = if marks.is_empty() { "Bookmarks".to_owned() } else { format!("Bookmarks ({})", marks.len()) };
                ui.selectable_value(tab, Tab::Bookmarks, label);
                if *tab != before {
                    *confirm = false;
                    *center = *tab == Tab::Contents;
                }
            });
            ui.add_space(6.0);
            if *tab == Tab::Contents {
                contents(ui, book, current, filter, center, colors, &mut act);
            } else {
                bookmarks(ui, marks, confirm, colors, &mut act);
            }
        });
        self.rect = Some(out.response.rect);
        act
    }

    /// The pointer is over the panel: the wheel belongs to it, not to the book.
    pub fn hovered(&self, ctx: &egui::Context) -> bool {
        self.rect.is_some_and(|r| ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| r.contains(p))))
    }
}

fn contents(ui: &mut egui::Ui, book: &Book, current: Option<usize>, filter: &mut String, center: &mut bool, colors: &Colors, act: &mut Option<Action>) {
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
                    *act = Some(Action::Go(entry.block));
                }
            });
        }
    });
    if shown == 0 && !book.toc.is_empty() {
        ui.label("No chapters match.");
    }
    *center = false;
}

fn bookmarks(ui: &mut egui::Ui, marks: &[Bookmark], confirm: &mut bool, colors: &Colors, act: &mut Option<Action>) {
    if marks.is_empty() {
        ui.label("No bookmarks yet. Press M to bookmark the current spot.");
        return;
    }
    egui::ScrollArea::vertical().id_salt("bookmark list").auto_shrink([false, false]).show(ui, |ui| {
        for (i, mark) in marks.iter().enumerate() {
            ui.horizontal_top(|ui| {
                if ui.button("\u{00D7}").on_hover_text("Delete bookmark").clicked() {
                    *act = Some(Action::DeleteBookmark(mark.id));
                }
                ui.vertical(|ui| {
                    let title = egui::RichText::new(&mark.title).strong().color(colors.fg);
                    if ui.add(egui::Button::new(title).frame(false)).clicked() {
                        *act = Some(Action::GoBookmark(i));
                    }
                    if !mark.snippet.is_empty() {
                        ui.label(egui::RichText::new(&mark.snippet).small().color(colors.fg));
                    }
                    ui.label(egui::RichText::new(format!("{}%", mark.percent)).small().weak());
                });
            });
            ui.add_space(6.0);
        }
        let text = if *confirm { "Press again to remove all" } else { "Remove all bookmarks of this book" };
        if ui.button(text).clicked() {
            if *confirm {
                *act = Some(Action::ClearBookmarks);
                *confirm = false;
            } else {
                *confirm = true;
            }
        }
    });
}
