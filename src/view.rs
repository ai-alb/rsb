//! The book column: which blocks are laid out, and how tall the others are taken to be.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use eframe::egui;

use crate::{epub, inline, note, pictures, theme, voice, Hits, Textures};
use crate::{look, BODY_SIZE, CHAPTER_END, CHAPTER_HEAD, NEAR, TEXTURE_KEEP};

/// What a block was laid out for: a change of any of these lays it out again.
#[derive(Clone, Copy, PartialEq)]
struct Key {
    body: u32,
    width: u32,
    line: u32,
    text: egui::Color32,
    link: egui::Color32,
    ppp: u32,
}

/// A block laid out. Kept so that a frame does not build the text job and lay it out again (R1).
pub struct Laid {
    key: Key,
    galley: Arc<egui::Galley>,
    lead: usize,
}

/// Laid out blocks by index. A block whose height was reset (font, size, width or spacing changed) is laid out again.
pub type Galleys = HashMap<usize, Laid>;

/// Extra space above a block from the book's margins, over the normal paragraph spacing.
fn margin(block: &epub::Block, body: f32) -> f32 {
    ((block.space - look::paragraph()).max(0.0) * body).round()
}

/// Measures the not yet measured blocks just above block `top`, before they scroll in. Returns how much taller
/// they are than guessed, so the view can move by the same amount and the text stays put.
pub fn premeasure(ctx: &egui::Context, book: &epub::Book, heights: &mut [f32], top: usize, body: f32, width: f32) -> f32 {
    let (mut above, mut shift) = (0.0_f32, 0.0_f32);
    for i in (0..top.min(book.blocks.len())).rev() {
        if above > NEAR {
            break;
        }
        let block = &book.blocks[i];
        if block.picture.is_none() && heights[i] == 0.0 {
            let guess = guess_height(book, block, 0.0, body, width);
            let color = egui::Color32::WHITE;
            let (job, _) = inline::job(block, body, look::line(), color, color, width);
            heights[i] = ctx.fonts_mut(|fonts| fonts.layout_job(job)).size().y;
            shift += heights[i] - guess;
        }
        above += guess_height(book, block, heights[i], body, width);
    }
    shift
}

/// Height of a block as the layout uses it: picture size, measured height, or a guess from the text length.
fn guess_height(book: &epub::Book, block: &epub::Block, measured: f32, body: f32, width: f32) -> f32 {
    if let Some(n) = block.picture {
        let p = &book.pictures[n];
        let w = (p.width as f32 * body / BODY_SIZE).min(width);
        p.height as f32 * w / p.width as f32
    } else if measured > 0.0 {
        measured
    } else {
        let size = (body * block.scale).round();
        let per_line = (width / (size * 0.5)).max(1.0);
        (block.text.len() as f32 / per_line).ceil().max(1.0) * size * look::line()
    }
}

/// Lays out only the blocks near the screen; the blocks before and after them are one gap of the same height each.
/// Returns the first block on screen, how far its top is above the window's top, and the top and bottom on screen of the
/// sentence `read` (block, bytes of its text) when that block is laid out.
/// `hold`: bring the `restore` block back that far above the top, not to the top.
pub fn show_blocks(ui: &mut egui::Ui, book: &epub::Book, heights: &mut [f32], galleys: &mut Galleys, textures: &mut Textures, body: f32, restore: Option<usize>, hold: Option<f32>, mark: Option<(usize, Range<usize>)>, read: Option<(usize, Range<usize>)>, lit: Option<(usize, Range<usize>)>, hits: &mut Hits) -> (usize, f32, Option<(f32, f32)>) {
    let colors = theme::now();
    // The chapter divider is the border colour with some text colour in it (a bit brighter than html `--bd`).
    let (text_color, line_color, link_color) = (colors.text, theme::blend(colors.text, colors.line, 0.3), colors.link);
    let width = ui.available_width();
    let clip = ui.clip_rect();
    // Not while a panel or popup is over the book.
    let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|_| ui.rect_contains_pointer(ui.clip_rect()));
    let zoom = body / BODY_SIZE;
    let mut first = None;
    let mut used = HashSet::new();
    let spacing = ui.spacing().item_spacing.y;
    // egui puts a target aligned to the top one item spacing below it.
    let held = egui::vec2(0.0, hold.map_or(0.0, |h| h + spacing));
    let mut into = 0.0;
    let mut spot = None;
    let origin = ui.cursor().top();
    let left = ui.cursor().left();
    // Extra height a chapter start adds: two spaces and the line.
    let chapter_gap = CHAPTER_END + 1.0 + CHAPTER_HEAD;
    let count = book.blocks.len();
    // Blocks `lo..hi` are near the window. `before`: height of everything above `lo`, `after`: of everything above `hi`, `y`: of all blocks.
    let (mut lo, mut hi) = (None, count);
    let (mut before, mut after, mut y, mut last_y) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
    let mut far_restore = None;
    for (i, (block, &height)) in book.blocks.iter().zip(heights.iter()).enumerate() {
        let gap = if block.chapter_start && i > 0 { chapter_gap } else { 0.0 } + margin(block, body);
        let h = guess_height(book, block, height, body, width);
        let top = origin + y + gap;
        if lo.is_none() && top + h > clip.top() - NEAR {
            lo = Some(i);
            before = y;
        }
        if lo.is_some() && hi == count && top >= clip.bottom() + NEAR {
            hi = i;
            after = y;
        }
        if restore == Some(i) {
            far_restore = Some(egui::Rect::from_min_size(egui::pos2(left, top), egui::vec2(width, h)));
        }
        last_y = y;
        y += gap + h + spacing;
    }
    let lo = lo.unwrap_or_else(|| {
        before = last_y;
        count.saturating_sub(1)
    });
    if lo > 0 {
        ui.allocate_space(egui::vec2(width, (before - spacing).max(0.0)));
    }
    for (k, (block, height)) in book.blocks[lo..hi].iter().zip(heights[lo..hi].iter_mut()).enumerate() {
        let i = lo + k;
        // Pictures: natural size times zoom, never wider than the column.
        let shown = block.picture.map(|n| {
            let p = &book.pictures[n];
            let w = (p.width as f32 * zoom).min(width);
            (n, egui::vec2(w, p.height as f32 * w / p.width as f32))
        });
        let guess = guess_height(book, block, *height, body, width);
        if block.chapter_start && i > 0 {
            ui.add_space(CHAPTER_END);
            let left = ui.cursor().left();
            ui.painter().hline(egui::Rangef::new(left, left + width), ui.cursor().top() + 0.5, egui::Stroke::new(1.0, line_color));
            ui.add_space(1.0 + CHAPTER_HEAD);
        }
        ui.add_space(margin(block, body));
        let top = ui.cursor().top();
        let near = top < clip.bottom() + NEAR && top + guess > clip.top() - NEAR;
        let visible = top < clip.bottom() && top + guess > clip.top();
        let rect = if !near {
            ui.allocate_space(egui::vec2(width, guess)).1
        } else if let Some((n, s)) = shown {
            used.insert(n);
            match textures.get(ui.ctx(), n, &book.pictures[n].data) {
                pictures::Shown::Ready(t) => {
                    let image = egui::Image::from_texture(egui::load::SizedTexture::new(t.id(), s));
                    let white = look::white_images();
                    ui.vertical_centered(|ui| {
                        // Behind the picture, so transparent parts show white (html CSS 1854 `img{background:#fff}`). Never inverted.
                        let back = white.then(|| ui.painter().add(egui::Shape::Noop));
                        let drawn = ui.add(image);
                        if let Some(back) = back {
                            ui.painter().set(back, egui::Shape::rect_filled(drawn.rect, 0.0, egui::Color32::WHITE));
                        }
                    })
                    .response
                    .rect
                }
                // Being decoded on a thread (R54): a grey box of the picture's size.
                pictures::Shown::Waiting => {
                    let rect = ui.allocate_space(egui::vec2(width, guess)).1;
                    let box_rect = egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + s.y / 2.0), s);
                    ui.painter().rect_filled(box_rect, 2.0, text_color.gamma_multiply(0.1));
                    rect
                }
                pictures::Shown::Failed => ui.allocate_space(egui::vec2(width, guess)).1,
            }
        } else if !visible && *height > 0.0 && read.as_ref().is_none_or(|(b, _)| *b != i) {
            // Height known and not on screen: nothing to lay out or paint.
            ui.allocate_space(egui::vec2(width, *height)).1
        } else {
            let color = text_color;
            let marked = mark.as_ref().filter(|(b, _)| *b == i).map(|(_, r)| r.clone());
            // A height of 0 was reset by a change of font, size, width or spacing; the rest is in the key.
            let key = Key { body: body.to_bits(), width: width.to_bits(), line: look::line().to_bits(), text: color, link: link_color, ppp: ui.ctx().pixels_per_point().to_bits() };
            let kept = galleys.get(&i).filter(|l| marked.is_none() && *height > 0.0 && l.key == key).map(|l| (l.galley.clone(), l.lead));
            let (galley, lead) = match kept {
                Some(laid) => laid,
                None => {
                    let has_mark = marked.is_some();
                    let (job, lead) = inline::job_marked(block, body, look::line(), color, link_color, width, marked);
                    let galley = ui.ctx().fonts_mut(|fonts| fonts.layout_job(job));
                    // The block with the search mark changes with the search: not kept.
                    if has_mark {
                        galleys.remove(&i);
                    } else {
                        galleys.insert(i, Laid { key, galley: galley.clone(), lead });
                    }
                    (galley, lead)
                }
            };
            // The whole column is taken, so that centred and right aligned rows have their place.
            let mut sense = egui::Sense::click_and_drag();
            sense -= egui::Sense::FOCUSABLE;
            let (rect, response) = ui.allocate_exact_size(egui::vec2(width, galley.size().y), sense);
            let pos = match galley.job.halign {
                egui::Align::LEFT => rect.left_top(),
                egui::Align::Center => rect.center_top(),
                egui::Align::RIGHT => rect.right_top(),
            };
            *height = rect.height();
            // Where the sentence being read is: the rows from its first to its last character.
            if let Some((_, range)) = read.as_ref().filter(|(b, _)| *b == i) {
                if let (Some(a), Some(z)) = (block.text.get(..range.start), block.text.get(..range.end)) {
                    let (a, z) = (lead + a.chars().count(), lead + z.chars().count());
                    let top = galley.pos_from_cursor(egui::text::CCursor::new(a)).min.y;
                    let bottom = galley.pos_from_cursor(egui::text::CCursor::new(z)).max.y;
                    spot = Some((pos.y + top, pos.y + bottom));
                }
            }
            if ui.is_rect_visible(rect) {
                // Under the text: the word being read.
                if let Some((_, range)) = lit.as_ref().filter(|(b, _)| *b == i) {
                    paint_lit(ui, &galley, pos, lead, &block.text, range, link_color);
                }
                egui::text_selection::LabelSelectionState::label_text_selection(ui, &response, pos, galley.clone(), color, egui::Stroke::NONE);
                // A plain click on text, for read aloud.
                if response.clicked() {
                    if let Some(p) = response.interact_pointer_pos().filter(|p| inline::link_at(block, &galley, lead, *p - pos).is_none()) {
                        let at = galley.cursor_from_pos(p - pos).index.0.saturating_sub(lead);
                        let byte = block.text.char_indices().nth(at).map_or(block.text.len(), |(b, _)| b);
                        hits.word = Some((i, byte));
                    }
                }
                if block.spans.iter().any(|s| s.link.is_some()) {
                    let text_rect = galley.rect.translate(pos.to_vec2()).expand(6.0);
                    let link = |p: egui::Pos2| if text_rect.contains(p) { inline::link_at(block, &galley, lead, p - pos) } else { None };
                    if response.hovered() && response.hover_pos().and_then(link).is_some() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if response.clicked() {
                        if let Some(l) = response.interact_pointer_pos().and_then(link) {
                            hits.click = Some(l);
                        }
                    }
                    // Note call-out near the pointer: the footnote preview.
                    if let Some(p) = pointer.filter(|p| rect.expand2(note::zone()).contains(*p)) {
                        if let Some(hit) = note::call_out_at(book, block, &galley, lead, pos, p) {
                            if hits.call.is_none_or(|(_, _, d)| hit.2 < d) {
                                hits.call = Some(hit);
                            }
                        }
                    }
                }
            }
            rect
        };
        if first.is_none() && rect.bottom() > clip.top() + 1.0 {
            first = Some(i);
            into = clip.top() - rect.top();
        }
        if restore == Some(i) {
            ui.scroll_to_rect_animation(rect.translate(held), Some(egui::Align::TOP), egui::style::ScrollAnimation::none());
        }
    }
    if hi < count {
        ui.allocate_space(egui::vec2(width, (y - after - spacing).max(0.0)));
    }
    // A jump target far from the window was not laid out: scroll to where it is reserved.
    if let (Some(rect), Some(r)) = (far_restore, restore) {
        if r < lo || r >= hi {
            ui.scroll_to_rect_animation(rect.translate(held), Some(egui::Align::TOP), egui::style::ScrollAnimation::none());
        }
    }
    galleys.retain(|i, _| (lo..hi).contains(i));
    if textures.count() > TEXTURE_KEEP {
        textures.keep(&used);
    }
    (first.unwrap_or(lo), into, spot)
}

/// The word being read (html `::highlight(tts)`, CSS 1845): the link colour at 40 % (soft block) or 75 % (strong block), or an
/// underline 2 px thick. A word that wraps has a piece on each row.
fn paint_lit(ui: &egui::Ui, galley: &egui::Galley, pos: egui::Pos2, lead: usize, text: &str, range: &Range<usize>, link: egui::Color32) {
    let (Some(a), Some(z)) = (text.get(..range.start), text.get(..range.end)) else { return };
    let (a, z) = (lead + a.chars().count(), lead + z.chars().count());
    let from = galley.pos_from_cursor(egui::text::CCursor::new(a));
    let to = galley.pos_from_cursor(egui::text::CCursor::new(z));
    let pieces = if (from.min.y - to.min.y).abs() < 1.0 {
        vec![egui::Rect::from_min_max(from.min, egui::pos2(to.min.x, to.max.y))]
    } else {
        vec![
            egui::Rect::from_min_max(from.min, egui::pos2(galley.rect.right(), from.max.y)),
            egui::Rect::from_min_max(egui::pos2(galley.rect.left(), to.min.y), egui::pos2(to.min.x, to.max.y)),
        ]
    };
    let mode = voice::highlight();
    for piece in pieces {
        let piece = piece.translate(pos.to_vec2());
        if mode == 1 {
            let y = piece.bottom() - 2.0;
            ui.painter().line_segment([egui::pos2(piece.left(), y), egui::pos2(piece.right(), y)], egui::Stroke::new(2.0, link));
        } else {
            ui.painter().rect_filled(piece, 2.0, link.gamma_multiply(if mode == 2 { 0.75 } else { 0.4 }));
        }
    }
}
