//! One block as an egui layout job: link colour, small raised footnote marks, and which link a click hits.

use eframe::egui;

use std::ops::Range;

use crate::css::{Align, Raise, Style};
use crate::{look, theme};
use crate::epub::Block;

/// Line height of headings (html 1.25).
const HEADING_LINE: f32 = 1.25;

fn family(style: &Style) -> egui::FontFamily {
    match (style.bold, style.italic) {
        (false, false) => egui::FontFamily::Proportional,
        (true, false) => egui::FontFamily::Name("b".into()),
        (false, true) => egui::FontFamily::Name("i".into()),
        (true, true) => egui::FontFamily::Name("bi".into()),
    }
}

/// `body` and `line`: body text size and line height factor. `width`: column width.
/// Also returns how many characters were put in front of the block's text (indent anchor).
pub fn job(block: &Block, body: f32, line: f32, color: egui::Color32, link: egui::Color32, width: f32) -> (egui::text::LayoutJob, usize) {
    job_marked(block, body, line, color, link, width, None)
}

/// As `job`, with the bytes `mark` of the block text marked (a search hit).
pub fn job_marked(block: &Block, body: f32, line: f32, color: egui::Color32, link: egui::Color32, width: f32, mark: Option<Range<usize>>) -> (egui::text::LayoutJob, usize) {
    let line = if block.heading { HEADING_LINE } else { line };
    let format = |style: &Style, linked: bool| {
        let size = (body * style.scale).round().max(6.0);
        let color = if linked { link } else { color };
        let mut f = egui::TextFormat { font_id: egui::FontId::new(size, family(style)), color, line_height: Some(size * line), ..Default::default() };
        if style.underline && style.raise == Raise::None {
            f.underline = egui::Stroke::new(1.0, color);
        }
        if style.raise != Raise::None {
            // A small font at the top (bottom) of the row reads as raised (lowered) text.
            f.line_height = None;
            f.valign = if style.raise == Raise::Sup { egui::Align::TOP } else { egui::Align::BOTTOM };
        }
        f
    };
    let halign = match block.align {
        Align::Center => egui::Align::Center,
        Align::Right => egui::Align::RIGHT,
        _ => egui::Align::LEFT,
    };
    // Justified (the default): body text unless the book centres it, headings only if the book says so.
    let justify = halign == egui::Align::LEFT
        && match look::align() {
            look::Alignment::Book => block.align == Align::Justify,
            look::Alignment::Left => false,
            look::Alignment::Justified => !block.heading || block.align == Align::Justify,
        };
    let mut job = egui::text::LayoutJob::default();
    let mut indent = if halign == egui::Align::LEFT { block.indent * body } else { 0.0 };
    let mut lead = 0;
    for span in &block.spans {
        let f = format(&span.style, span.link.is_some());
        // The span in up to three pieces: before the mark, the mark, after it.
        let cuts = match mark.as_ref().filter(|m| m.start < span.end && m.end > span.start) {
            Some(m) => {
                let (from, to) = (m.start.max(span.start), m.end.min(span.end));
                [(span.start, from, false), (from, to, true), (to, span.end, false)]
            }
            None => [(span.start, span.end, false), (0, 0, false), (0, 0, false)],
        };
        for (from, to, hit) in cuts {
            if to <= from {
                continue;
            }
            let mut f = f.clone();
            if hit {
                f.background = theme::MARK;
                f.color = theme::MARK_TEXT;
            }
            if indent > 0.0 && lead == 0 {
                // Justifying a row drops space before its first glyph, so a zero width glyph goes first.
                job.append("\u{200B}", 0.0, f.clone());
                lead = 1;
                job.append(&block.text[from..to], indent, f);
                indent = 0.0;
            } else {
                job.append(&block.text[from..to], 0.0, f);
            }
        }
    }
    job.wrap.max_width = width;
    job.halign = halign;
    job.justify = justify;
    (job, lead)
}

/// The link under `local` (a point relative to the galley), if any. A click just beside a link counts:
/// footnote marks are only a few pixels wide.
pub fn link_at(block: &Block, galley: &egui::Galley, lead: usize, local: egui::Vec2) -> Option<usize> {
    let index = galley.cursor_from_pos(local).index.0;
    let mut beside = None;
    for span in &block.spans {
        let Some(link) = span.link else { continue };
        let start = lead + block.text[..span.start].chars().count();
        let end = start + block.text[span.start..span.end].chars().count();
        if index >= start && index < end {
            return Some(link);
        }
        if index == end {
            beside = Some(link);
        }
    }
    beside
}
