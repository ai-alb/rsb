//! The left panel over the book (html `#toc`): tabs Contents (with a filter) and Bookmarks.

use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Stroke};

use crate::db::Bookmark;
use crate::epub::Book;
use crate::icons::Icons;
use crate::scroll::Glide;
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
/// Hover peek (html): the pointer at the left window edge for 60 ms, or on the contents button for 120 ms, opens the
/// panel; leaving it (plus 14 px of slack) closes it after 250 ms; a click in it or on the button keeps it open.
const EDGE: f32 = 2.0;
const EDGE_AFTER: Duration = Duration::from_millis(60);
const BUTTON_AFTER: Duration = Duration::from_millis(120);
const LEAVE_AFTER: Duration = Duration::from_millis(250);
const SLACK: f32 = 14.0;
/// The bookmarks panel pops up after a bookmark press and hides again after this long.
const POP_SHOWN: Duration = Duration::from_secs(1);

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
    /// Open by hover only: closes when the pointer leaves, until a click keeps it open.
    pub peek: bool,
    /// The pointer rests at the window edge or on the button: when it started, and how long it must last.
    wait: Option<(Instant, Duration)>,
    /// The pointer was on the contents button last frame.
    on_button: bool,
    /// When the pointer left the peeking panel.
    leave: Option<Instant>,
    /// Open by a bookmark press only: when it opened. It hides after `POP_SHOWN`, unless the user clicks in it or presses T.
    pop: Option<Instant>,
    /// The wheel glides in both lists as in the book (html: one scroller, `glideBy`).
    glide: Glide,
}

impl Sidebar {
    pub fn toggle(&mut self) {
        // T while the panel pops up: keep it open.
        if self.pop.take().is_some() {
            return;
        }
        self.open = !self.open;
        self.center = self.open;
        self.peek = false;
    }

    /// A bookmark was added or removed: shows the Bookmarks tab. A closed panel hides again after `POP_SHOWN`.
    pub fn pop_bookmarks(&mut self) {
        self.tab = Tab::Bookmarks;
        self.confirm = false;
        if !self.open {
            self.open = true;
            self.peek = false;
            self.center = false;
            self.pop = Some(Instant::now());
        } else if self.pop.is_some() {
            self.pop = Some(Instant::now());
        }
    }

    /// The panel is up for a moment after a bookmark press.
    pub fn popping(&self) -> bool {
        self.pop.is_some()
    }

    /// Once per frame, before the panel is drawn (html hover peek). `button`: where the contents button is.
    pub fn hover(&mut self, ctx: &egui::Context, button: Option<egui::Rect>) {
        let (pointer, down, pressed, moved) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.any_down(), i.pointer.any_pressed(), i.pointer.delta() != egui::Vec2::ZERO));
        let on_button = matches!((pointer, button), (Some(p), Some(r)) if r.contains(p));
        let entered = on_button && !self.on_button;
        self.on_button = on_button;
        if !self.open {
            self.peek = false;
            self.leave = None;
            self.pop = None;
            let edge = pointer.is_some_and(|p| p.x <= ctx.content_rect().left() + EDGE);
            let after = if on_button {
                Some(BUTTON_AFTER)
            } else if edge {
                Some(EDGE_AFTER)
            } else {
                None
            };
            match after {
                Some(after) if !down => {
                    // The button: on arrival only (html pointerenter). The edge: on movement (html pointermove).
                    if self.wait.is_none() && (if on_button { entered } else { moved }) {
                        self.wait = Some((Instant::now(), after));
                    }
                }
                _ => self.wait = None,
            }
            if let Some((since, after)) = self.wait {
                let rest = after.saturating_sub(since.elapsed());
                if rest.is_zero() {
                    self.wait = None;
                    self.open = true;
                    self.center = true;
                    self.peek = true;
                } else {
                    ctx.request_repaint_after(rest);
                }
            }
            return;
        }
        self.wait = None;
        if let Some(at) = self.pop {
            let rest = POP_SHOWN.saturating_sub(at.elapsed());
            if pressed && pointer.is_some_and(|p| self.rect.is_some_and(|r| r.contains(p))) {
                // A click in the panel keeps it open.
                self.pop = None;
            } else if rest.is_zero() {
                self.pop = None;
                self.open = false;
                return;
            } else {
                ctx.request_repaint_after(rest);
                return;
            }
        }
        if !self.peek {
            self.leave = None;
            return;
        }
        let Some(rect) = self.rect else { return };
        // A press in the panel keeps it open.
        if pressed && pointer.is_some_and(|p| rect.contains(p)) {
            self.peek = false;
            self.leave = None;
            return;
        }
        if down {
            return;
        }
        if pointer.is_some_and(|p| p.x <= rect.right() + SLACK) {
            self.leave = None;
        } else {
            let since = *self.leave.get_or_insert_with(Instant::now);
            let rest = LEAVE_AFTER.saturating_sub(since.elapsed());
            if rest.is_zero() {
                self.open = false;
                self.peek = false;
                self.leave = None;
            } else {
                ctx.request_repaint_after(rest);
            }
        }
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
            // A press of `Remove all bookmarks` does not wait for the next time the panel opens (R47).
            self.confirm = false;
            return None;
        }
        let mut act = None;
        let screen = ctx.content_rect();
        let limit = WIDTH_MAX.min(screen.width() * 0.85).max(1.0);
        let width = self.width.unwrap_or(WIDTH).max(WIDTH_MIN).min(limit);
        let size = egui::vec2(width, (screen.bottom() - from).max(1.0));
        let at = egui::pos2(screen.left(), from);
        egui::Area::new(egui::Id::unique("contents panel")).order(egui::Order::Middle).fixed_pos(at).show(ctx, |ui| {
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
            let Sidebar { tab, filter, center, confirm, glide, .. } = &mut *self;
            if *tab == Tab::Contents {
                contents(&mut body, book, top, filter, center, glide, colors, &mut act);
            } else {
                bookmarks(&mut body, book.is_some(), marks, confirm, glide, icons, colors, &mut act);
            }
            // The grip, drawn last so that it lies over the rows.
            let strip = egui::Rect::from_min_max(egui::pos2(rect.right() - GRIP, rect.top()), rect.right_bottom());
            let grip = ui.interact(strip, ui.scope_id().with("grip"), egui::Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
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
        // Taller than html (4 px), so that tabs and filter box are easy to hit.
        let pad = egui::vec2(8.0 * theme::ZOOM, 8.0 * theme::ZOOM);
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
                let frame = egui::Frame::new().fill(colors.bg).stroke(Stroke::new(1.0, colors.border)).corner_radius(radius).inner_margin(egui::Margin::symmetric(10, 8));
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

/// A vertical list whose wheel glides like the book's (`scroll::Glide`). The wheel counts only while the pointer is over the panel.
fn scroller(ui: &mut egui::Ui, id: &str, glide: &mut Glide, add: impl FnOnce(&mut egui::Ui)) {
    let held = !ui.rect_contains_pointer(ui.max_rect());
    // The wheel is left to `Glide`.
    let source = egui::scroll_area::ScrollSource { mouse_wheel: false, ..Default::default() };
    let mut area = egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).scroll_source(source);
    if let Some(offset) = glide.step(ui.ctx(), held) {
        area = area.vertical_scroll_offset(offset);
    }
    let out = area.show(ui, add);
    glide.follow(out.state.clamped_offset().y, out.content_size.y, out.inner_rect);
}

#[allow(clippy::too_many_arguments)]
fn contents(ui: &mut egui::Ui, book: Option<&Book>, top: usize, filter: &str, center: &mut bool, glide: &mut Glide, colors: &Colors, act: &mut Option<Action>) {
    let Some(book) = book else { return };
    if book.toc.is_empty() {
        note(ui, "This book has no contents list.", colors);
        return;
    }
    let current = Sidebar::current(book, top);
    let words: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
    let mut shown = 0;
    scroller(ui, "contents list", glide, |ui| {
        ui.add_space(6.0 * theme::ZOOM);
        for (i, entry) in book.toc.iter().enumerate() {
            // Lower case only when there is a filter (R48): the title is copied for each entry in each frame otherwise.
            if !words.is_empty() {
                let lower = entry.title.to_lowercase();
                if !words.iter().all(|w| lower.contains(w.as_str())) {
                    continue;
                }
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

#[allow(clippy::too_many_arguments)]
fn bookmarks(ui: &mut egui::Ui, has_book: bool, marks: &[Bookmark], confirm: &mut bool, glide: &mut Glide, icons: &Icons, colors: &Colors, act: &mut Option<Action>) {
    if !has_book {
        note(ui, "Open a book to add bookmarks.", colors);
        return;
    }
    if marks.is_empty() {
        note(ui, "No bookmarks yet. Press M to bookmark the current spot.", colors);
        return;
    }
    let close_size = 28.0 * theme::ZOOM;
    scroller(ui, "bookmark list", glide, |ui| {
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
            let response = ui.interact(main, ui.scope_id().with(("mark", mark.id)), egui::Sense::click());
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
            // Delete removes the focused row, or the row under the pointer while no text box has the keys (html `bj`).
            if (response.has_focus() || (response.hovered() && !ui.ctx().egui_wants_keyboard_input())) && ui.input(|i| i.key_pressed(egui::Key::Delete)) {
                *act = Some(Action::DeleteBookmark(mark.id));
            }
            let spot = egui::pos2(rect.right() - 8.0 * theme::ZOOM - close_size / 2.0, rect.center().y);
            let cross = egui::Rect::from_center_size(spot, egui::Vec2::splat(close_size));
            if widgets::close(ui, cross, ui.scope_id().with(("unmark", mark.id)), icons, colors.border, colors).on_hover_text("Delete bookmark").clicked() {
                *act = Some(Action::DeleteBookmark(mark.id));
            }
        }
        ui.add_space(10.0 * theme::ZOOM);
        ui.horizontal(|ui| {
            ui.add_space(PAD.x);
            let label = if *confirm { "Press again to remove all" } else { "Remove all bookmarks of this book" };
            let edge = if *confirm { theme::RED } else { colors.border };
            let pad = egui::vec2(8.0 * theme::ZOOM, 6.0 * theme::ZOOM);
            let response = widgets::danger(ui, label, widgets::font(12.0 * theme::ZOOM), pad, 8.0 * theme::ZOOM, None, Color32::TRANSPARENT, edge, colors.fg);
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
