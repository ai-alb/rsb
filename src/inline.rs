//! One block as an egui layout job: link colour, small raised footnote marks, and which link a click hits.

use eframe::egui;

use crate::epub::Block;

/// Size of raised text (html `sup`) relative to the body text.
const SUP_SCALE: f32 = 0.75;

/// `size` and `line`: body or heading size and line height factor. `width`: column width.
pub fn job(block: &Block, size: f32, line: f32, color: egui::Color32, link: egui::Color32, width: f32) -> egui::text::LayoutJob {
    let base = egui::TextFormat { font_id: egui::FontId::proportional(size), color, line_height: Some(size * line), ..Default::default() };
    let mut job = egui::text::LayoutJob::default();
    let mut at = 0;
    for span in &block.spans {
        if span.start > at {
            job.append(&block.text[at..span.start], 0.0, base.clone());
        }
        let mut format = base.clone();
        if span.link.is_some() {
            format.color = link;
            if !span.sup {
                format.underline = egui::Stroke::new(1.0, link);
            }
        }
        if span.sup {
            // A small font at the top of the row reads as raised text.
            format.font_id = egui::FontId::proportional((size * SUP_SCALE).round());
            format.line_height = None;
            format.valign = egui::Align::TOP;
        }
        job.append(&block.text[span.start..span.end], 0.0, format);
        at = span.end;
    }
    if at < block.text.len() {
        job.append(&block.text[at..], 0.0, base);
    }
    job.wrap.max_width = width;
    job.halign = egui::Align::Min;
    job.justify = !block.heading;
    job
}

/// The link under `local` (a point relative to the galley), if any. A click just beside a link counts:
/// footnote marks are only a few pixels wide.
pub fn link_at(block: &Block, galley: &egui::Galley, local: egui::Vec2) -> Option<usize> {
    let index = galley.cursor_from_pos(local).index.0;
    let mut beside = None;
    for span in &block.spans {
        let Some(link) = span.link else { continue };
        let start = block.text[..span.start].chars().count();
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
