//! Footnote preview (html `fnIsRef`, `fnClean`, `fnPlace`, `fnOpen`): the pointer rests on a note call-out
//! and the note's text shows in a small window beside it. A click still jumps to the note.

use std::time::{Duration, Instant};

use eframe::egui;

use crate::css::{Align, Raise};
use crate::epub::{Block, Book, Call, Link, Span};
use crate::inline;
use crate::theme::Colors;

/// The pointer counts as on a call-out up to this far (points) sideways / up-down from the number (html `FN_PX`, `FN_PY`).
const ZONE_X: f32 = 16.0;
const ZONE_Y: f32 = 14.0;
/// Rest on a call-out this long before the preview opens (html 90 ms).
const OPEN_AFTER: Duration = Duration::from_millis(90);
/// The preview stays this long after the pointer left the call-out (html 450 ms) or the preview itself (html 350 ms).
const CLOSE_AFTER: Duration = Duration::from_millis(450);
const CLOSE_AFTER_PREVIEW: Duration = Duration::from_millis(350);
/// Preview size limits (html `#fnp`): width 440, height 46 % of the window but at most 340.
const MAX_WIDTH: f32 = 440.0;
const MAX_HEIGHT: f32 = 340.0;
const HEIGHT_SHARE: f32 = 0.46;
/// Space kept free at the window edge, and between call-out and preview.
const MARGIN: f32 = 8.0;
const GAP: f32 = 6.0;
/// Padding and border of the preview (html `#fnp`).
const PAD_X: i8 = 14;
const PAD_Y: i8 = 10;
const BORDER: f32 = 2.0;
/// More text than this is a whole section, not a note.
const MAX_NOTE: usize = 4000;
/// Preview text size relative to the body text (html .82).
const TEXT_SCALE: f32 = 0.82;
/// Space between the paragraphs of a note, in note text sizes (html `#fnp p` margin .45em).
const PARAGRAPH: f32 = 0.45;

/// What the pointer is on: the link, the call-out rectangle on screen, and the distance from the pointer to its centre.
pub type Hit = (usize, egui::Rect, f32);

/// `[ ( ` and whitespace before, `] ) ` and whitespace after (html mark patterns).
fn bare(text: &str) -> &str {
    let t = text.trim_start_matches(|c: char| c.is_whitespace() || c == '[' || c == '(');
    t.trim_end_matches(|c: char| c.is_whitespace() || c == ']' || c == ')')
}

/// A number, a symbol or a short letter code (html `FN_MARK`): `3`, `[12]`, `fn 4`, `*`, `†`, `a`, `iv`.
fn is_mark(text: &str) -> bool {
    let t = bare(text);
    let n = t.chars().count();
    if n == 0 {
        return false;
    }
    if n <= 4 && t.chars().all(|c| "*†‡§¶".contains(c)) {
        return true;
    }
    if n <= 2 && t.chars().all(|c| c.is_ascii_alphabetic()) {
        return true;
    }
    if n <= 6 && t.chars().all(|c| "ivxlcIVXLC".contains(c)) {
        return true;
    }
    let lower = t.to_lowercase();
    let body = ["footnote", "endnote", "note", "fn", "nt", "n"].iter().find_map(|&p| lower.strip_prefix(p)).unwrap_or(lower.as_str());
    let body = body.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '.' | '#' | '-'));
    (1..=4).contains(&body.chars().count()) && body.chars().all(|c| c.is_ascii_digit())
}

/// Variation selectors, zero width space and joiners, byte order mark.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{fe00}'..='\u{fe0f}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}')
}

/// The mark that points back from a note to the text (html `FN_BACK`): a number, a symbol, a letter, an arrow, "back".
fn is_back(text: &str) -> bool {
    // Books put invisible characters after the arrow (U+FE0E: "show as text, not as emoji"): they do not count.
    let seen: String = text.chars().filter(|&c| !is_invisible(c)).collect();
    let t = bare(&seen);
    let n = t.chars().count();
    if n == 0 {
        return false;
    }
    let lower = t.to_lowercase();
    (n <= 4 && t.chars().all(|c| c.is_ascii_digit()))
        || (n == 1 && "*†‡§¶".contains(t))
        || (n == 1 && t.chars().all(|c| c.is_ascii_alphabetic()))
        || t.chars().all(|c| "↩↑⤴⤶↵^".contains(c))
        || lower == "back"
        || lower == "return"
}

/// Does this linked stretch look like a note call-out (html `fnIsRef`, sure case)? A mark that opens its block is the
/// note's own back-link.
fn is_call_out(block: &Block, span: &Span) -> bool {
    let text = &block.text[span.start..span.end];
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let chars = trimmed.chars().count();
    match span.call {
        Call::No => return false,
        // The book says so: even at the start of a block.
        Call::Yes => return true,
        _ => {}
    }
    if block.text[..span.start].trim().is_empty() {
        return false;
    }
    match span.call {
        Call::Id => chars <= 8 || is_mark(text),
        Call::Class => chars <= 12 || is_mark(text),
        _ => is_mark(text) || (span.style.raise == Raise::Sup && chars <= 8),
    }
}

/// The call-out of `block` nearest to `pointer` inside the zone around it, if any. `origin`: where the galley sits on screen.
pub fn call_out_at(book: &Book, block: &Block, galley: &egui::Galley, lead: usize, origin: egui::Pos2, pointer: egui::Pos2) -> Option<Hit> {
    let mut best: Option<Hit> = None;
    for span in &block.spans {
        let Some(link) = span.link else { continue };
        if !matches!(book.links.get(link), Some(Link::Block(..))) || !is_call_out(block, span) {
            continue;
        }
        let first = lead + block.text[..span.start].chars().count();
        let last = first + block.text[span.start..span.end].chars().count();
        let a = galley.pos_from_cursor(egui::text::CCursor::new(first));
        let b = galley.pos_from_cursor(egui::text::CCursor::new(last));
        // A mark that wraps onto the next row keeps to its first row.
        let right = if b.min.y == a.min.y { b.max.x } else { a.max.x + 1.0 };
        let rect = egui::Rect::from_min_max(a.min, egui::pos2(right.max(a.min.x), a.max.y)).translate(origin.to_vec2());
        if !rect.expand2(zone()).contains(pointer) {
            continue;
        }
        let distance = pointer.distance(rect.center());
        if best.is_none_or(|(_, _, d)| distance < d) {
            best = Some((link, rect, distance));
        }
    }
    best
}

/// How far around a block a call-out can still be hit.
pub fn zone() -> egui::Vec2 {
    egui::vec2(ZONE_X, ZONE_Y)
}

/// The note `link` points to (html `fnClean`): every paragraph of the element it sits in, without the back-links
/// and the punctuation that followed the number, pictures and links dropped. None: not a note (a whole section,
/// nothing left).
fn note_blocks(book: &Book, link: usize) -> Option<Vec<Block>> {
    let Some(Link::Block(start, end)) = book.links.get(link) else { return None };
    let len = book.blocks.len();
    if *start >= len {
        return None;
    }
    let range = &book.blocks[*start..(*end).max(*start + 1).min(len)];
    // A note ends where a chapter starts.
    let range = &range[..range.iter().skip(1).position(|b| b.chapter_start).map_or(range.len(), |n| n + 1)];
    if range.iter().map(|b| b.text.chars().count()).sum::<usize>() > MAX_NOTE {
        return None;
    }
    let mut strip = true;
    let mut out = Vec::new();
    for block in range {
        if let Some(clean) = clean(book, block, strip) {
            strip = false;
            out.push(clean);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// One paragraph of a note. `strip`: it is the first one, so the punctuation after the removed number goes.
fn clean(book: &Book, block: &Block, strip: bool) -> Option<Block> {
    if block.picture.is_some() {
        return None;
    }
    let mut text = String::new();
    let mut spans: Vec<Span> = Vec::new();
    // A link may be cut into several spans (`[<sup>1</sup>]`): judge its whole text, as html `a.textContent`.
    let mut run: Option<(usize, bool)> = None;
    for (i, span) in block.spans.iter().enumerate() {
        let part = &block.text[span.start..span.end];
        let points = span.link.is_some_and(|l| !matches!(book.links.get(l), Some(Link::Url(_))));
        if points && run.is_none_or(|(l, _)| Some(l) != span.link) {
            let link = span.link.unwrap_or_default();
            let same = block.spans[i..].iter().take_while(|s| s.link == span.link);
            let whole: String = same.clone().map(|s| &block.text[s.start..s.end]).collect();
            run = Some((link, same.clone().any(|s| s.back) || is_back(&whole)));
        }
        if points && run.is_some_and(|(_, back)| back) {
            continue;
        }
        let start = text.len();
        text.push_str(part);
        // Html shows the note outside the book's CSS: only tags count (bold, italic, raised, headings), not the book's
        // font sizes. So sizes go back to the body size, except raised marks and headings.
        let mut style = span.style;
        if !block.heading && style.raise == Raise::None {
            style.scale = 1.0;
        }
        spans.push(Span { start, end: text.len(), link: None, style, back: false, call: Call::Auto });
    }
    if strip {
        let cut = text.len() - text.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '–' | '—' | ':' | '.' | ')' | ']')).len();
        text.drain(..cut);
        spans.retain_mut(|s| {
            s.start = s.start.saturating_sub(cut);
            s.end = s.end.saturating_sub(cut);
            s.end > s.start
        });
    }
    let keep = text.trim_end().len();
    text.truncate(keep);
    spans.retain_mut(|s| {
        s.end = s.end.min(keep);
        s.end > s.start
    });
    if text.is_empty() || spans.is_empty() {
        return None;
    }
    Some(Block { text, spans, heading: block.heading, chapter_start: false, picture: None, align: Align::Unset, indent: 0.0, scale: 1.0, space: 0.0 })
}

/// The preview: waiting to open, open, or idle.
#[derive(Default)]
pub struct Preview {
    /// Call-out the pointer rests on (waiting) or whose preview is open.
    link: Option<usize>,
    anchor: Option<egui::Rect>,
    /// When the pointer came to rest on `link`.
    since: Option<Instant>,
    /// The note; Some = open.
    text: Option<Vec<Block>>,
    /// The open preview on screen, as of last frame.
    popup: Option<egui::Rect>,
    /// The pointer left; the preview closes after the delay.
    left: Option<(Instant, Duration)>,
    /// Closed (Esc, click, no note behind it): no preview for this call-out until the pointer leaves it.
    muted: Option<usize>,
    /// Scroll offset and text size when `link` was set: a change closes the preview.
    offset: f32,
    body: f32,
    on_popup: bool,
    /// Counts the previews opened: each has its own window and scroll state, so that a short note's size is not
    /// carried over to a long one.
    serial: u64,
}

impl Preview {
    pub fn is_open(&self) -> bool {
        self.text.is_some()
    }

    /// The pointer is on the open preview: the wheel scrolls it, not the book.
    pub fn holds_wheel(&self, ctx: &egui::Context) -> bool {
        match (self.text.is_some(), self.popup, ctx.input(|i| i.pointer.hover_pos())) {
            (true, Some(rect), Some(pointer)) => rect.contains(pointer),
            _ => false,
        }
    }

    fn close(&mut self) {
        self.link = None;
        self.anchor = None;
        self.since = None;
        self.text = None;
        self.popup = None;
        self.left = None;
    }

    /// Esc: close, and stay closed while the pointer stays on this call-out.
    pub fn dismiss(&mut self) {
        self.muted = self.link.or(self.muted);
        self.close();
    }

    /// Once per frame, after the book is laid out. `hit`: the call-out under the pointer. `offset`: scroll offset.
    pub fn update(&mut self, ctx: &egui::Context, book: &Book, hit: Option<Hit>, offset: f32, body: f32, line_height: f32, colors: &Colors) {
        let (pointer, pressed, focused) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.any_pressed(), i.viewport().focused.unwrap_or(true)));
        let on_popup = self.text.is_some() && matches!((self.popup, pointer), (Some(rect), Some(p)) if rect.contains(p));
        // A moved view (scroll, jump, zoom) or a window that lost focus ends the preview.
        if self.link.is_some() && ((offset - self.offset).abs() > 0.5 || (body - self.body).abs() > 0.5 || !focused) {
            self.close();
        }
        // A click in the text closes it (html `mousedown`); a click on the preview does not.
        if pressed && !on_popup {
            self.dismiss();
        }
        if on_popup {
            self.left = None;
        } else {
            match hit {
                Some((link, rect, _)) if self.muted != Some(link) => {
                    self.muted = None;
                    if self.link == Some(link) {
                        self.left = None;
                        self.anchor = Some(rect);
                    } else {
                        self.close();
                        self.link = Some(link);
                        self.anchor = Some(rect);
                        self.since = Some(Instant::now());
                        self.offset = offset;
                        self.body = body;
                    }
                }
                _ => {
                    if hit.is_none() {
                        self.muted = None;
                    }
                    if self.text.is_some() {
                        let delay = if self.on_popup { CLOSE_AFTER_PREVIEW } else { CLOSE_AFTER };
                        if self.left.is_none() {
                            self.left = Some((Instant::now(), delay));
                        }
                    } else {
                        // Left before it opened: forget it.
                        self.link = None;
                        self.since = None;
                    }
                }
            }
        }
        self.on_popup = on_popup;
        if let (Some(link), Some(since)) = (self.link, self.since) {
            if self.text.is_none() {
                let wait = OPEN_AFTER.saturating_sub(since.elapsed());
                if wait.is_zero() {
                    self.text = note_blocks(book, link);
                    if self.text.is_some() {
                        self.serial += 1;
                        ctx.request_repaint();
                    }
                    if self.text.is_none() {
                        // No note behind it: not asked again until the pointer leaves.
                        self.muted = Some(link);
                        self.close();
                    }
                } else {
                    ctx.request_repaint_after(wait);
                }
            }
        }
        if let Some((since, delay)) = self.left {
            let rest = delay.saturating_sub(since.elapsed());
            if rest.is_zero() {
                self.close();
            } else {
                ctx.request_repaint_after(rest);
            }
        }
        self.draw(ctx, body, line_height, colors);
    }

    /// The preview window (html `fnPlace`): below the call-out, centred on it, kept inside the window; above it when
    /// there is no room below.
    fn draw(&mut self, ctx: &egui::Context, body: f32, line_height: f32, colors: &Colors) {
        let (Some(blocks), Some(anchor)) = (self.text.as_ref(), self.anchor) else { return };
        let screen = ctx.content_rect();
        let width = MAX_WIDTH.min(screen.width() - 2.0 * MARGIN).max(120.0);
        let pad_x = 2.0 * (PAD_X as f32 + BORDER);
        let pad_y = 2.0 * (PAD_Y as f32 + BORDER);
        let size = (body * TEXT_SCALE).round().max(8.0);
        // Every paragraph of the note in its own style (italic, bold, raised), left aligned, links as plain text.
        let gap = (size * PARAGRAPH).round();
        let galleys: Vec<_> = blocks
            .iter()
            .map(|block| {
                let (mut job, _) = inline::job(block, size, line_height, colors.text, colors.text, width - pad_x);
                job.justify = false;
                ctx.fonts_mut(|fonts| fonts.layout_job(job))
            })
            .collect();
        let total = galleys.iter().map(|g| g.size().y).sum::<f32>() + gap * galleys.len().saturating_sub(1) as f32;
        let max_height = (screen.height() * HEIGHT_SHARE).min(MAX_HEIGHT);
        let inner = total.min((max_height - pad_y).max(size));
        let height = inner + pad_y;
        let x = (anchor.center().x - width / 2.0).max(screen.left() + MARGIN).min((screen.right() - width - MARGIN).max(screen.left() + MARGIN));
        let mut y = anchor.bottom() + GAP;
        if y + height > screen.bottom() - MARGIN {
            y = if anchor.top() - GAP - height >= screen.top() + MARGIN { anchor.top() - GAP - height } else { (screen.bottom() - height - MARGIN).max(screen.top() + MARGIN) };
        }
        let serial = self.serial;
        let frame = egui::Frame::new()
            .fill(colors.bg)
            .stroke(egui::Stroke::new(BORDER, crate::theme::blend(colors.fg, colors.line, 0.4)))
            .corner_radius(10.0)
            .inner_margin(egui::Margin::symmetric(PAD_X, PAD_Y))
            .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: egui::Color32::from_black_alpha(110) });
        let area = egui::Area::new(egui::Id::unique(("footnote preview", self.serial))).order(egui::Order::Foreground).fixed_pos(egui::pos2(x, y)).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(width - pad_x);
                ui.set_max_height(inner);
                egui::ScrollArea::vertical().id_salt(serial).max_height(inner).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = gap;
                    for galley in galleys {
                        ui.add(egui::Label::new(galley).selectable(false));
                    }
                });
            });
        });
        self.popup = Some(area.response.rect);
    }
}
