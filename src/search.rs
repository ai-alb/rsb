//! Search in the book (html `#srch`, `runSearch`, `stepHit`): a panel at the top right with the hits grouped by
//! chapter, a box, and the count. The book text is in memory, so a search is one pass over it, no index.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Stroke, StrokeKind};

use crate::epub::Book;
use crate::sidebar::Sidebar;
use crate::theme::{self, Colors, ZOOM};
use crate::widgets;

/// Hit cap (html `HMAX`): bounds the list for very common strings.
const HIT_MAX: usize = 2000;
/// Shortest search (html: "Type at least 2 characters").
const MIN_CHARS: usize = 2;
/// Typing pauses this long before the search runs (html 250 ms).
const TYPE_WAIT: Duration = Duration::from_millis(250);
/// Panel width, row height, group heading height (html 380, 52, 26 px, zoomed).
const PANEL_WIDTH: f32 = 380.0 * ZOOM;
const ROW: f32 = 52.0 * ZOOM;
const ROW_BOX: f32 = 50.0 * ZOOM;
const HEAD: f32 = 26.0 * ZOOM;
/// Characters of context shown before and after a hit (html 35 and 45).
const BEFORE: usize = 35;
const AFTER: usize = 45;

struct Hit {
    block: usize,
    /// Byte range of the hit in the block text.
    bytes: Range<usize>,
    pre: String,
    mid: String,
    post: String,
}

enum Kind {
    /// Chapter heading.
    Head(String),
    /// Index into the hits.
    Row(usize),
}

struct Entry {
    y: f32,
    kind: Kind,
}

/// What the panel asks the app to do.
pub enum Action {
    /// Bring this block to the top. `push`: first jump since the panel opened, so Back can return.
    Goto { block: usize, push: bool },
}

#[derive(Default)]
pub struct Search {
    pub open: bool,
    query: String,
    /// The folded text the hits belong to.
    found: String,
    hits: Vec<Hit>,
    entries: Vec<Entry>,
    height: f32,
    cur: Option<usize>,
    capped: bool,
    /// When the box last changed; the search runs after `TYPE_WAIT`.
    typed: Option<Instant>,
    /// Give the box the keyboard once.
    focus: bool,
    /// Back already has the place the search started from.
    pushed: bool,
    /// Bring this hit into view in the list once.
    reveal: Option<usize>,
    box_hot: bool,
    rect: Option<egui::Rect>,
}

/// Lower case, one character for one character, white space as a plain space.
fn fold(c: char) -> char {
    if c.is_whitespace() {
        ' '
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}

fn normal(query: &str) -> String {
    query.split_whitespace().collect::<Vec<_>>().join(" ").chars().map(fold).collect()
}

/// White space runs become one space; the ends keep theirs (html `flat`).
fn flat(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

/// Title of the chapter's own contents entry, else the last one before it (html `chLabel`).
fn label(book: &Book, start: usize, chapter: usize) -> String {
    Sidebar::current(book, start)
        .and_then(|i| book.toc.get(i))
        .map(|e| e.title.trim().to_owned())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| format!("Section {}", chapter + 1))
}

impl Search {
    pub fn open_panel(&mut self) {
        self.open = true;
        self.focus = true;
    }

    /// `/`: opens the panel when there is a book.
    pub fn open_panel_if(&mut self, book: bool) {
        if book {
            self.open_panel();
        }
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open_panel();
        }
    }

    /// Hides the panel and the mark in the text. The hits stay for the next time.
    pub fn close(&mut self) {
        self.open = false;
        self.pushed = false;
    }

    /// A new book: nothing is left.
    pub fn reset(&mut self) {
        *self = Search::default();
    }

    /// The book was replaced by the whole of it: block numbers changed, so the same words are searched again.
    pub fn rerun(&mut self) {
        self.hits.clear();
        self.entries.clear();
        self.height = 0.0;
        self.cur = None;
        self.reveal = None;
        self.found.clear();
        if !self.query.is_empty() {
            self.typed = Some(Instant::now());
        }
    }

    /// The point is on the panel as last drawn.
    pub fn contains(&self, at: egui::Pos2) -> bool {
        self.rect.is_some_and(|r| r.contains(at))
    }

    /// The pointer is on the panel: the wheel belongs to it, not to the book.
    pub fn hovered(&self, ctx: &egui::Context) -> bool {
        self.rect.is_some_and(|r| ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| r.contains(p))))
    }

    /// The current hit, to mark in the text: block and byte range.
    pub fn mark(&self) -> Option<(usize, Range<usize>)> {
        let hit = self.cur.filter(|_| self.open).and_then(|k| self.hits.get(k))?;
        Some((hit.block, hit.bytes.clone()))
    }

    /// Do the hits belong to what is in the box?
    fn fresh(&self) -> bool {
        self.found == normal(&self.query)
    }

    /// N / Shift+N (html `stepHit`). `top`: first block on screen.
    pub fn next(&mut self, direction: i64, top: usize) -> Option<Action> {
        if !self.open || self.hits.is_empty() || !self.fresh() {
            return None;
        }
        self.step(direction, top)
    }

    /// One hit on from the current one; with none current, the first at or after `top` (the last before it going back),
    /// wrapping round the book.
    fn step(&mut self, direction: i64, top: usize) -> Option<Action> {
        let n = self.hits.len() as i64;
        let k = match self.cur {
            Some(c) => (c as i64 + direction).rem_euclid(n) as usize,
            None if direction > 0 => self.hits.iter().position(|h| h.block >= top).unwrap_or(0),
            None => self.hits.iter().rposition(|h| h.block < top).unwrap_or(self.hits.len() - 1),
        };
        self.go(k)
    }

    fn go(&mut self, k: usize) -> Option<Action> {
        let block = self.hits.get(k)?.block;
        self.cur = Some(k);
        self.reveal = Some(k);
        let push = !self.pushed;
        self.pushed = true;
        Some(Action::Goto { block, push })
    }

    /// Searches the whole book for what is in the box (html `runSearch`).
    fn run(&mut self, book: &Book) {
        self.typed = None;
        self.cur = None;
        self.hits.clear();
        self.entries.clear();
        self.height = 0.0;
        self.capped = false;
        self.found = normal(&self.query);
        let q: Vec<char> = self.found.chars().collect();
        if q.len() < MIN_CHARS {
            return;
        }
        let (mut chapter, mut chapter_start, mut group) = (0, 0, None);
        // One buffer for all blocks (R41): a new vector per block is an allocation per block, 100,000 in a large book.
        let mut chars: Vec<(usize, char)> = Vec::new();
        'blocks: for (i, block) in book.blocks.iter().enumerate() {
            if block.chapter_start && i > 0 {
                chapter += 1;
                chapter_start = i;
            }
            if block.picture.is_some() || block.text.len() < q.len() {
                continue;
            }
            chars.clear();
            chars.extend(block.text.char_indices().map(|(b, c)| (b, fold(c))));
            let mut at = 0;
            while at + q.len() <= chars.len() {
                if chars[at].1 != q[0] || !chars[at..at + q.len()].iter().zip(&q).all(|(a, b)| a.1 == *b) {
                    at += 1;
                    continue;
                }
                let start = chars[at].0;
                let end = chars.get(at + q.len()).map_or(block.text.len(), |c| c.0);
                if group != Some(chapter) {
                    group = Some(chapter);
                    self.entries.push(Entry { y: self.height, kind: Kind::Head(label(book, chapter_start, chapter)) });
                    self.height += HEAD;
                }
                let before: Vec<char> = block.text[..start].chars().rev().take(BEFORE + 1).collect();
                let pre: String = before.iter().take(BEFORE).rev().collect();
                let after: Vec<char> = block.text[end..].chars().take(AFTER + 1).collect();
                let post: String = after.iter().take(AFTER).collect();
                self.entries.push(Entry { y: self.height, kind: Kind::Row(self.hits.len()) });
                self.height += ROW;
                self.hits.push(Hit {
                    block: i,
                    bytes: start..end,
                    pre: format!("{}{}", if before.len() > BEFORE { "\u{2026}" } else { "" }, flat(&pre)),
                    mid: flat(&block.text[start..end]),
                    post: format!("{}{}", flat(&post), if after.len() > AFTER { "\u{2026}" } else { "" }),
                });
                if self.hits.len() >= HIT_MAX {
                    self.capped = true;
                    break 'blocks;
                }
                at += q.len();
            }
        }
    }

    /// The line under the box (html `updInfo`).
    fn info(&self) -> String {
        let q = self.found.chars().count();
        if self.query.trim().is_empty() || (self.typed.is_none() && q == 0) {
            return String::new();
        }
        if self.typed.is_some() {
            return String::new();
        }
        if q < MIN_CHARS {
            return "Type at least 2 characters.".to_owned();
        }
        if self.hits.is_empty() {
            return "No results".to_owned();
        }
        let n = self.hits.len();
        let place = self.cur.map(|c| format!("{} / ", c + 1)).unwrap_or_default();
        if self.capped {
            format!("{place}First {n} shown. Refine your search")
        } else if self.cur.is_some() {
            format!("{place}{n}")
        } else {
            format!("{n} {}", if n == 1 { "result" } else { "results" })
        }
    }

    /// Draws the panel from `from` (lower edge of the bar) down, right side. Returns where to go.
    pub fn show(&mut self, ctx: &egui::Context, from: f32, book: &Book, top: usize, colors: &Colors) -> Option<Action> {
        if !self.open {
            self.rect = None;
            return None;
        }
        if let Some(at) = self.typed {
            let rest = TYPE_WAIT.saturating_sub(at.elapsed());
            if rest.is_zero() {
                self.run(book);
            } else {
                ctx.request_repaint_after(rest);
            }
        }
        let screen = ctx.content_rect();
        let side = 10.0 * ZOOM;
        let width = PANEL_WIDTH.min(screen.width() - 2.0 * side).max(120.0);
        let at = egui::pos2(screen.right() - side - width, from + 2.0 * ZOOM);
        let room = (screen.bottom() - at.y - side).max(100.0);
        let list_max = (room - 120.0 * ZOOM).max(80.0);
        let pad: i8 = 14;
        let inner = width - 2.0 * (pad as f32 + 1.0);
        let gap = 8.0 * ZOOM;
        let info = self.info();
        let (mut changed, mut enter, mut arrow, mut shift, mut clicked) = (false, false, 0_i64, false, None);
        let reveal = self.reveal.take();
        let focus = std::mem::take(&mut self.focus);
        let frame = egui::Frame::new()
            .fill(colors.ui)
            .stroke(Stroke::new(1.0, colors.border))
            .corner_radius(10.0 * ZOOM)
            .inner_margin(egui::Margin::same(pad))
            .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(110) });
        let (entries, hits, cur, height, box_hot) = (&self.entries, &self.hits, self.cur, self.height, self.box_hot);
        let area = egui::Area::new(egui::Id::unique("search panel")).order(egui::Order::Middle).fixed_pos(at).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(inner);
                ui.set_max_height((room - 2.0 * (pad as f32 + 1.0)).max(60.0));
                ui.spacing_mut().item_spacing = egui::vec2(0.0, gap);
                // The box.
                let edge = if box_hot { theme::ACCENT } else { colors.border };
                let boxed = egui::Frame::new().fill(colors.bg).stroke(Stroke::new(1.0, edge)).corner_radius(6.0 * ZOOM).inner_margin(egui::Margin::symmetric(12, 7));
                let edit = boxed
                    .show(ui, |ui| {
                        egui::TextEdit::singleline(&mut self.query)
                            .id(egui::Id::unique("search box"))
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::ZERO)
                            .font(widgets::font(15.0 * ZOOM))
                            .hint_text("Search in book\u{2026}")
                            .desired_width((inner - 26.0).max(1.0))
                            .show(ui)
                    })
                    .inner;
                let response = edit.response;
                self.box_hot = response.has_focus() || response.hovered();
                if focus {
                    response.request_focus();
                }
                changed = response.changed();
                if response.has_focus() {
                    ui.input_mut(|i| {
                        if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                            arrow = 1;
                        }
                        if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                            arrow = -1;
                        }
                    });
                }
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    enter = true;
                    shift = ui.input(|i| i.modifiers.shift);
                }
                // The line under it, always its height so that the list does not jump.
                let line = widgets::text(ui, &info, widgets::font(12.0 * ZOOM), inner, 1);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(inner, (12.0 * ZOOM * 1.35).round().max(line.size().y)), egui::Sense::hover());
                ui.painter().galley(rect.min, line, colors.fg.gamma_multiply(0.7));
                if !entries.is_empty() {
                    egui::ScrollArea::vertical().id_salt("search list").max_height(list_max).auto_shrink([false, true]).show_viewport(ui, |ui, view| {
                        let (_, area) = ui.allocate_space(egui::vec2(ui.available_width(), height));
                        let first = entries.partition_point(|e| e.y + HEAD.max(ROW) < view.top());
                        for entry in &entries[first..] {
                            if entry.y > view.bottom() {
                                break;
                            }
                            let top = area.top() + entry.y;
                            match &entry.kind {
                                Kind::Head(text) => {
                                    let galley = widgets::text(ui, text, widgets::bold(11.0 * ZOOM), area.width() - 12.0 * ZOOM, 1);
                                    ui.painter().galley(egui::pos2(area.left() + 6.0 * ZOOM, top + 8.0 * ZOOM), galley, colors.fg.gamma_multiply(0.65));
                                }
                                Kind::Row(k) => {
                                    let rect = egui::Rect::from_min_size(egui::pos2(area.left(), top), egui::vec2(area.width(), ROW_BOX));
                                    let response = ui.interact(rect, egui::Id::unique(("search row", *k)), egui::Sense::click());
                                    let current = cur == Some(*k);
                                    let edge = if response.hovered() || current { theme::ACCENT } else { Color32::TRANSPARENT };
                                    let fill = if current { colors.bg } else { Color32::TRANSPARENT };
                                    ui.painter().rect(rect, 6.0 * ZOOM, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
                                    let galley = row_text(ui, &hits[*k], rect.width() - 16.0 * ZOOM - 2.0, colors);
                                    ui.painter().galley(rect.min + egui::vec2(8.0 * ZOOM + 1.0, 5.0 * ZOOM + 1.0), galley, colors.fg);
                                    if response.clicked() {
                                        clicked = Some(*k);
                                    }
                                }
                            }
                        }
                        if let Some(k) = reveal {
                            if let Some(entry) = entries.iter().find(|e| matches!(e.kind, Kind::Row(r) if r == k)) {
                                let rect = egui::Rect::from_min_size(egui::pos2(area.left(), area.top() + entry.y), egui::vec2(area.width(), ROW));
                                ui.scroll_to_rect(rect, None);
                            }
                        }
                    });
                }
            });
        });
        self.rect = Some(area.response.rect);
        if changed {
            self.typed = Some(Instant::now());
            self.cur = None;
        }
        if let Some(k) = clicked {
            return self.go(k);
        }
        if enter {
            self.typed = None;
            if !self.fresh() {
                self.run(book);
            }
            if self.hits.is_empty() {
                return None;
            }
            return self.step(if shift { -1 } else { 1 }, top);
        }
        if arrow != 0 && !self.hits.is_empty() && self.fresh() && self.typed.is_none() {
            return self.step(arrow, top);
        }
        None
    }
}

/// The hit's words in the list: the hit in bold accent colour, two rows at most (html `#sres .sr`).
fn row_text(ui: &egui::Ui, hit: &Hit, width: f32, colors: &Colors) -> Arc<egui::Galley> {
    let size = 13.0 * ZOOM;
    let plain = egui::TextFormat { font_id: widgets::font(size), color: colors.fg, line_height: Some(size * 1.4), ..Default::default() };
    let hot = egui::TextFormat { font_id: widgets::bold(size), color: theme::ACCENT, line_height: Some(size * 1.4), ..Default::default() };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = 2;
    job.append(&hit.pre, 0.0, plain.clone());
    job.append(&hit.mid, 0.0, hot);
    job.append(&hit.post, 0.0, plain);
    ui.painter().layout_job(job)
}
