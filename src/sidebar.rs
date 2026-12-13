//! The left panel over the book (html `#toc`): tabs Contents (with a filter) and Bookmarks.

use eframe::egui::{self, Color32, Stroke};

use crate::db::Bookmark;
use crate::epub::Book;
use crate::icons::Icons;
use crate::theme::{self, Colors};
use crate::widgets;

/// Panel width at the start, and its limits, in points (html 300, 200, 720, zoomed).
const WIDTH: f32 = 300.0 * theme::ZOOM;
const WIDTH_MIN: f32 = 200.0 * theme::ZOOM;
const WIDTH_MAX: f32 = 720.0 * theme::ZOOM;
/// Indent per nesting level, and the padding of a row.
const INDENT: f32 = 14.0 * theme::ZOOM;
const PAD: egui::Vec2 = egui::vec2(14.0 * theme::ZOOM, 7.0 * theme::ZOOM);
/// Width of the drag strip at the right edge.
const GRIP: f32 = 10.0;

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
    /// Width chosen by dragging; None = the default.
    pub width: Option<f32>,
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

    /// Shows the panel from `from` (lower edge of the bar) downwards. Returns what was clicked.
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ctx: &egui::Context, from: f32, book: Option<&Book>, top: usize, marks: &[Bookmark], icons: &Icons, colors: &Colors) -> Option<Action> {
        if !self.open {
            self.rect = None;
            return None;
        }
        let mut act = None;
        let screen = ctx.content_rect();
        let limit = WIDTH_MAX.min(screen.width() * 0.85).max(1.0);
        let width = self.width.unwrap_or(WIDTH).max(WIDTH_MIN).min(limit);
        let size = egui::vec2(width, (screen.bottom() - from).max(1.0));
        let at = egui::pos2(screen.left(), from);
        egui::Area::new(egui::Id::new("contents panel")).order(egui::Order::Middle).fixed_pos(at).show(ctx, |ui| {
            // The whole rectangle takes clicks, so that none reach the book below.
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::click());
            let shadow = egui::Shadow { offset: [4, 0], blur: 16, spread: 0, color: Color32::from_black_alpha(80) };
            ui.painter().add(shadow.as_shape(rect, 0.0));
            ui.painter().rect_filled(rect, 0.0, colors.ui);
            ui.painter().vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, colors.border));
            let inner = egui::Rect::from_min_max(rect.min, egui::pos2(rect.right() - 1.0, rect.bottom()));
            let mut body = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
            body.spacing_mut().item_spacing = egui::Vec2::ZERO;
            self.head(&mut body, book, marks.len(), colors);
            let Sidebar { tab, filter, center, confirm, .. } = &mut *self;
            if *tab == Tab::Contents {
                contents(&mut body, book, top, filter, center, colors, &mut act);
            } else {
                bookmarks(&mut body, book.is_some(), marks, confirm, icons, colors, &mut act);
            }
            // The grip, drawn last so that it lies over the rows.
            let strip = egui::Rect::from_min_max(egui::pos2(rect.right() - GRIP, rect.top()), rect.right_bottom());
            let grip = ui.interact(strip, ui.id().with("grip"), egui::Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if grip.hovered() || grip.dragged() {
                ui.painter().vline(rect.right() - 1.0, rect.y_range(), Stroke::new(2.0, theme::ACCENT));
            }
            if grip.dragged() {
                if let Some(p) = grip.interact_pointer_pos() {
                    self.width = Some((p.x - rect.left()).max(WIDTH_MIN).min(limit));
                }
            }
        });
        self.rect = Some(egui::Rect::from_min_size(at, size));
        act
    }

    /// The two tabs and the filter box (html `#tt`).
    fn head(&mut self, ui: &mut egui::Ui, book: Option<&Book>, count: usize, colors: &Colors) {
        let side = 10.0 * theme::ZOOM;
        let gap = 4.0 * theme::ZOOM;
        let font = widgets::font(12.0 * theme::ZOOM);
        let pad = egui::vec2(8.0 * theme::ZOOM, 4.0 * theme::ZOOM);
        let radius = 6.0 * theme::ZOOM;
        ui.add_space(9.0 * theme::ZOOM);
        let half = ((ui.available_width() - 2.0 * side - gap) / 2.0).max(1.0);
        let before = self.tab;
        ui.horizontal(|ui| {
            ui.add_space(side);
            let marked = if count == 0 { "Bookmarks".to_owned() } else { format!("Bookmarks ({count})") };
            for (tab, label) in [(Tab::Contents, "Contents"), (Tab::Bookmarks, marked.as_str())] {
                let selected = self.tab == tab;
                let (fill, edge) = if selected { (colors.bg, colors.mark) } else { (Color32::TRANSPARENT, colors.border) };
                if widgets::button(ui, label, font.clone(), pad, radius, Some(half), fill, edge, colors.fg).clicked() {
                    self.tab = tab;
                }
                ui.add_space(gap);
            }
        });
        if self.tab != before {
            self.confirm = false;
            self.center = self.tab == Tab::Contents;
        }
        if self.tab == Tab::Contents && book.is_some() {
            ui.add_space(gap + 2.0);
            ui.horizontal(|ui| {
                ui.add_space(side);
                let room = (ui.available_width() - side).max(1.0);
                let frame = egui::Frame::new().fill(colors.bg).stroke(Stroke::new(1.0, colors.border)).corner_radius(radius).inner_margin(egui::Margin::symmetric(10, 5));
                frame.show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter)
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::ZERO)
                            .font(widgets::font(13.0 * theme::ZOOM))
                            .hint_text("Filter chapters\u{2026}")
                            .desired_width((room - 22.0).max(1.0)),
                    );
                });
            });
        }
        ui.add_space(6.0 * theme::ZOOM);
        let (line, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
        ui.painter().rect_filled(line, 0.0, colors.border);
    }

    /// The pointer is over the panel: the wheel belongs to it, not to the book.
    pub fn hovered(&self, ctx: &egui::Context) -> bool {
        self.rect.is_some_and(|r| ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| r.contains(p))))
    }
}

/// A dimmed line of text where a list would be.
fn note(ui: &mut egui::Ui, message: &str, colors: &Colors) {
    let width = (ui.available_width() - 2.0 * PAD.x).max(1.0);
    let galley = widgets::text(ui, message, widgets::font(13.0 * theme::ZOOM), width, 4);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), galley.size().y + 20.0 * theme::ZOOM), egui::Sense::hover());
    ui.painter().galley(rect.min + egui::vec2(PAD.x, 10.0 * theme::ZOOM), galley, colors.fg.gamma_multiply(0.7));
}

fn separator(ui: &egui::Ui, rect: egui::Rect, colors: &Colors) {
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, colors.sep));
}

fn contents(ui: &mut egui::Ui, book: Option<&Book>, top: usize, filter: &str, center: &mut bool, colors: &Colors, act: &mut Option<Action>) {
    let Some(book) = book else { return };
    if book.toc.is_empty() {
        note(ui, "This book has no contents list.", colors);
        return;
    }
    let current = Sidebar::current(book, top);
    let words: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
    let mut shown = 0;
    egui::ScrollArea::vertical().id_salt("contents list").auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(6.0 * theme::ZOOM);
        for (i, entry) in book.toc.iter().enumerate() {
            let lower = entry.title.to_lowercase();
            if !words.iter().all(|w| lower.contains(w.as_str())) {
                continue;
            }
            shown += 1;
            let is_current = current == Some(i);
            let width = ui.available_width();
            let left = PAD.x + INDENT * entry.level as f32;
            let size = 14.0 * theme::ZOOM;
            let font = if is_current { widgets::bold(size) } else { widgets::font(size) };
            let title = if entry.title.is_empty() { "\u{2026}" } else { entry.title.as_str() };
            let galley = widgets::text(ui, title, font, (width - left - PAD.x).max(40.0), 8);
            let (rect, response) = ui.allocate_exact_size(egui::vec2(width, galley.size().y + 2.0 * PAD.y), egui::Sense::click());
            if ui.is_rect_visible(rect) {
                let hot = response.hovered();
                if is_current || hot {
                    let share = if is_current { 0.18 } else { 0.12 };
                    ui.painter().rect_filled(rect, 0.0, theme::ACCENT.gamma_multiply(share));
                }
                if is_current {
                    let edge = egui::Rect::from_min_size(rect.min, egui::vec2(3.0 * theme::ZOOM, rect.height()));
                    ui.painter().rect_filled(edge, 0.0, theme::ACCENT);
                }
                let ink = if is_current || hot { theme::ACCENT } else { colors.fg };
                ui.painter().galley(rect.min + egui::vec2(left, PAD.y), galley, ink);
                separator(ui, rect, colors);
            }
            if is_current && *center {
                response.scroll_to_me(Some(egui::Align::Center));
            }
            if response.clicked() {
                *act = Some(Action::Go(entry.block));
            }
        }
        if shown == 0 {
            note(ui, "No chapters match.", colors);
        }
    });
    *center = false;
}

fn bookmarks(ui: &mut egui::Ui, has_book: bool, marks: &[Bookmark], confirm: &mut bool, icons: &Icons, colors: &Colors, act: &mut Option<Action>) {
    if !has_book {
        note(ui, "Open a book to add bookmarks.", colors);
        return;
    }
    if marks.is_empty() {
        note(ui, "No bookmarks yet. Press M to bookmark the current spot.", colors);
        return;
    }
    let close_size = 28.0 * theme::ZOOM;
    egui::ScrollArea::vertical().id_salt("bookmark list").auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(6.0 * theme::ZOOM);
        for (i, mark) in marks.iter().enumerate() {
            let width = ui.available_width();
            let body = (width - close_size - 12.0 * theme::ZOOM).max(1.0);
            let room = (body - PAD.x - 4.0 * theme::ZOOM).max(40.0);
            let title = widgets::text(ui, &mark.title, widgets::bold(13.0 * theme::ZOOM), room, 1);
            let snippet = (!mark.snippet.is_empty()).then(|| widgets::text(ui, &mark.snippet, widgets::font(13.0 * theme::ZOOM), room, 2));
            let when = format!("{} \u{00B7} {}%", mark.created, mark.percent);
            let when = widgets::text(ui, &when, widgets::font(11.0 * theme::ZOOM), room, 1);
            let gap = 2.0 * theme::ZOOM;
            let pad = 6.0 * theme::ZOOM;
            let height = title.size().y + snippet.as_ref().map_or(0.0, |s| s.size().y + gap) + gap + when.size().y + 2.0 * pad;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
            let main = egui::Rect::from_min_size(rect.min, egui::vec2(body, height));
            let response = ui.interact(main, ui.id().with(("mark", mark.id)), egui::Sense::click());
            let ink = if response.hovered() { theme::ACCENT } else { colors.fg };
            let x = rect.left() + PAD.x;
            let mut y = rect.top() + pad;
            let next = y + title.size().y + gap;
            ui.painter().galley(egui::pos2(x, y), title, ink);
            y = next;
            if let Some(s) = snippet {
                let next = y + s.size().y + gap;
                ui.painter().galley(egui::pos2(x, y), s, ink.gamma_multiply(0.85));
                y = next;
            }
            ui.painter().galley(egui::pos2(x, y), when, ink.gamma_multiply(0.6));
            separator(ui, rect, colors);
            if response.clicked() {
                *act = Some(Action::GoBookmark(i));
            }
            let spot = egui::pos2(rect.right() - 8.0 * theme::ZOOM - close_size / 2.0, rect.center().y);
            let cross = egui::Rect::from_center_size(spot, egui::Vec2::splat(close_size));
            if widgets::close(ui, cross, ui.id().with(("unmark", mark.id)), icons, colors.border, colors).on_hover_text("Delete bookmark").clicked() {
                *act = Some(Action::DeleteBookmark(mark.id));
            }
        }
        ui.add_space(10.0 * theme::ZOOM);
        ui.horizontal(|ui| {
            ui.add_space(PAD.x);
            let label = if *confirm { "Press again to remove all" } else { "Remove all bookmarks of this book" };
            let edge = if *confirm { theme::RED } else { colors.border };
            let pad = egui::vec2(8.0 * theme::ZOOM, 6.0 * theme::ZOOM);
            let response = widgets::button(ui, label, widgets::font(12.0 * theme::ZOOM), pad, 8.0 * theme::ZOOM, None, Color32::TRANSPARENT, edge, colors.fg);
            if response.clicked() {
                if *confirm {
                    *act = Some(Action::ClearBookmarks);
                    *confirm = false;
                } else {
                    *confirm = true;
                }
            }
        });
        ui.add_space(10.0 * theme::ZOOM);
    });
}
