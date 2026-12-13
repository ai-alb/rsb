#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod epub;
mod fonts;
mod inline;
mod note;
mod pictures;
mod scroll;
mod theme;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui;

/// Defaults of the old html (`DEF`): size 28, width 960 (text column 904), text 80 %, background 60 % (Bright), line 1.6, paragraph 0.8 em, justified.
const BODY_SIZE: f32 = 28.0;
/// Page zoom limits as body text size: 8 px = 29 %, 84 px = 300 %.
const SIZE_RANGE: std::ops::RangeInclusive<f32> = 8.0..=84.0;
/// How long the zoom percentage stays on screen after the last zoom step.
const ZOOM_SHOWN: Duration = Duration::from_millis(1200);
/// Space above and below the line between chapters (html `.ch` padding).
const CHAPTER_END: f32 = 240.0;
const CHAPTER_HEAD: f32 = 260.0;
/// Text column of the old html: `#book` 960 px minus 2 x 28 px side padding.
const WIDTH: f32 = 904.0;
const LINE: f32 = 1.6;
const PARAGRAPH: f32 = 0.8;
const TEXT_PCT: f32 = 80.0;
const BACK_PCT: f32 = 60.0;
/// Blocks this far (points) beyond the window are measured once, so their real height is known before they scroll in
/// (a height change above the window would shift the text on screen). Measured blocks off screen cost nothing.
const NEAR: f32 = 800.0;
/// Jumps remembered for Back.
const HISTORY: usize = 100;
/// Frames a jump target is held at the top while the blocks above it are measured.
const SETTLE: u8 = 2;
const MESSAGE_TIME: Duration = Duration::from_secs(6);

#[derive(Default)]
struct App {
    book: Option<epub::Book>,
    /// Measured height per block; 0 = not laid out yet.
    heights: Vec<f32>,
    width: f32,
    /// Changes per opened book, so the new one starts at the top.
    opened: u32,
    message: Option<(String, Instant)>,
    cjk_loaded: bool,
    /// Page zoom (Ctrl + wheel), stored as the body text size before rounding.
    size: f32,
    /// Last zoom step; the percentage is shown for `ZOOM_SHOWN` after it.
    zoom_shown: Option<Instant>,
    /// First block on screen.
    top: usize,
    /// Block to bring back to the top after a re-layout.
    restore: Option<usize>,
    /// First block on screen before each link jump, newest last (Back).
    history: Vec<usize>,
    /// Block to bring to the top again for a few frames after a jump: blocks above it get measured meanwhile.
    settle: Option<(usize, u8)>,
    /// Smooth wheel scrolling.
    glide: scroll::Glide,
    /// Decoded pictures; None = could not be decoded.
    textures: Textures,
    /// Footnote preview.
    note: note::Preview,
}

/// What the pointer did to the text this frame.
#[derive(Default)]
struct Hits {
    /// Link clicked.
    click: Option<usize>,
    /// Note call-out under the pointer (nearest one).
    call: Option<note::Hit>,
}

type Textures = HashMap<usize, Option<egui::TextureHandle>>;
/// Above this many textures, those off screen are dropped.
const TEXTURE_KEEP: usize = 24;

impl App {
    fn open(&mut self, ctx: &egui::Context, path: &Path) {
        let result = std::fs::read(path)
            .map_err(|e| format!("Cannot read file: {e}"))
            .and_then(|data| epub::open(&data).map_err(str::to_owned));
        match result {
            Ok(book) => {
                if !self.cjk_loaded && (fonts::needs_cjk(&book.title) || book.blocks.iter().any(|b| fonts::needs_cjk(&b.text))) {
                    self.cjk_loaded = fonts::load(ctx, true);
                }
                let title = if book.title.is_empty() { "rsbk".to_owned() } else { format!("{} - rsbk", book.title) };
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
                self.message = (book.failed > 0).then(|| (format!("{} chapter(s) could not be read.", book.failed), Instant::now()));
                self.heights = vec![0.0; book.blocks.len()];
                self.opened = self.opened.wrapping_add(1);
                self.top = 0;
                self.restore = None;
                self.history.clear();
                self.settle = None;
                self.textures.clear();
                self.glide = Default::default();
                self.book = Some(book);
            }
            Err(e) => self.message = Some((e, Instant::now())),
        }
    }
}

impl App {
    /// A click on link `link` of the open book.
    fn follow(&mut self, ctx: &egui::Context, link: usize) {
        let Some(book) = &self.book else { return };
        match book.links.get(link) {
            Some(epub::Link::Block(block)) => {
                let block = *block;
                if self.history.len() >= HISTORY {
                    self.history.remove(0);
                }
                self.history.push(self.top);
                self.jump(ctx, block);
            }
            Some(epub::Link::Url(url)) => {
                // No shell: the address is one argument. `epub::classify` lets only http, https and mailto through.
                let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url.as_str()]).spawn();
            }
            _ => self.message = Some(("Link target not available.".to_owned(), Instant::now())),
        }
    }

    /// Brings `block` to the top.
    fn jump(&mut self, ctx: &egui::Context, block: usize) {
        self.restore = Some(block);
        self.settle = Some((block, SETTLE));
        self.glide.stop();
        ctx.request_repaint();
    }
}

/// Text size of a block: headings are a third larger.
fn text_size(block: &epub::Block, body: f32) -> f32 {
    if block.heading {
        (body * 4.0 / 3.0).round()
    } else {
        body
    }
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
        let size = text_size(block, body);
        let per_line = (width / (size * 0.5)).max(1.0);
        (block.text.len() as f32 / per_line).ceil().max(1.0) * size * LINE
    }
}

/// Lays out only the blocks near the screen; the blocks before and after them are one gap of the same height each.
/// Returns the first block on screen.
fn show_blocks(ui: &mut egui::Ui, book: &epub::Book, heights: &mut [f32], textures: &mut Textures, body: f32, restore: Option<usize>, hits: &mut Hits) -> usize {
    let text_color = theme::colors(TEXT_PCT, BACK_PCT).text;
    let heading_color = theme::colors(TEXT_PCT + 15.0, BACK_PCT).text;
    let line_color = theme::colors(TEXT_PCT, BACK_PCT).line;
    let link_color = theme::colors(TEXT_PCT, BACK_PCT).link;
    let width = ui.available_width();
    let clip = ui.clip_rect();
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let zoom = body / BODY_SIZE;
    let mut first = None;
    let mut used = HashSet::new();
    let spacing = ui.spacing().item_spacing.y;
    let origin = ui.cursor().top();
    let left = ui.cursor().left();
    // Extra height a chapter start adds: two spaces and the line, each followed by the item spacing.
    let chapter_gap = CHAPTER_END + 1.0 + CHAPTER_HEAD + 2.0 * spacing;
    let count = book.blocks.len();
    // Blocks `lo..hi` are near the window. `before`: height of everything above `lo`, `after`: of everything above `hi`, `y`: of all blocks.
    let (mut lo, mut hi) = (None, count);
    let (mut before, mut after, mut y, mut last_y) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
    let mut far_restore = None;
    for (i, (block, &height)) in book.blocks.iter().zip(heights.iter()).enumerate() {
        let gap = if block.chapter_start && i > 0 { chapter_gap } else { 0.0 };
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
        let size = text_size(block, body);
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
        let top = ui.cursor().top();
        let near = top < clip.bottom() + NEAR && top + guess > clip.top() - NEAR;
        let visible = top < clip.bottom() && top + guess > clip.top();
        let rect = if !near {
            ui.allocate_space(egui::vec2(width, guess)).1
        } else if let Some((n, s)) = shown {
            used.insert(n);
            let texture = textures.entry(n).or_insert_with(|| {
                let image = pictures::decode(&book.pictures[n].data)?;
                Some(ui.ctx().load_texture(format!("picture{n}"), image, egui::TextureOptions::LINEAR))
            });
            match texture {
                Some(t) => {
                    let image = egui::Image::from_texture(egui::load::SizedTexture::new(t.id(), s));
                    ui.vertical_centered(|ui| ui.add(image)).response.rect
                }
                None => ui.allocate_space(egui::vec2(width, guess)).1,
            }
        } else if !visible && *height > 0.0 {
            // Height known and not on screen: nothing to lay out or paint.
            ui.allocate_space(egui::vec2(width, *height)).1
        } else {
            let color = if block.heading { heading_color } else { text_color };
            let job = inline::job(block, size, LINE, color, link_color, width);
            let galley = ui.ctx().fonts_mut(|fonts| fonts.layout_job(job));
            let (pos, galley, response) = egui::Label::new(galley).layout_in_ui(ui);
            let rect = response.rect;
            *height = rect.height();
            if ui.is_rect_visible(rect) {
                egui::text_selection::LabelSelectionState::label_text_selection(ui, &response, pos, galley.clone(), color, egui::Stroke::NONE);
                if !block.spans.is_empty() {
                    let link = |p: egui::Pos2| inline::link_at(block, &galley, p - pos);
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
                        if let Some(hit) = note::call_out_at(book, block, &galley, pos, p) {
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
        }
        if restore == Some(i) {
            ui.scroll_to_rect_animation(rect, Some(egui::Align::TOP), egui::style::ScrollAnimation::none());
        }
    }
    if hi < count {
        ui.allocate_space(egui::vec2(width, (y - after - spacing).max(0.0)));
    }
    // A jump target far from the window was not laid out: scroll to where it is reserved.
    if let (Some(rect), Some(r)) = (far_restore, restore) {
        if r < lo || r >= hi {
            ui.scroll_to_rect_animation(rect, Some(egui::Align::TOP), egui::style::ScrollAnimation::none());
        }
    }
    if textures.len() > TEXTURE_KEEP {
        textures.retain(|n, _| used.contains(n));
    }
    first.unwrap_or(lo)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let dropped = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(path) = dropped {
            let ctx = ui.ctx().clone();
            self.open(&ctx, &path);
        }
        let zoom = ui.input(|i| i.zoom_delta());
        if zoom != 1.0 && self.book.is_some() {
            self.zoom_shown = Some(Instant::now());
            let before = self.size.round();
            self.size = (self.size * zoom).clamp(*SIZE_RANGE.start(), *SIZE_RANGE.end());
            if self.size.round() != before {
                self.heights.fill(0.0);
                self.restore = Some(self.top);
                self.glide.stop();
            }
        }
        // Back: B or Alt + Left, to where the last link was clicked.
        let back = ui.input(|i| i.key_pressed(egui::Key::B) || (i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft)));
        if back {
            if let Some(block) = self.history.pop() {
                let ctx = ui.ctx().clone();
                self.jump(&ctx, block);
            }
        }
        // Fullscreen: F toggles, Esc leaves it.
        let (key_f, key_esc, full) = ui.input(|i| (i.key_pressed(egui::Key::F) && i.modifiers.is_none(), i.key_pressed(egui::Key::Escape), i.viewport().fullscreen.unwrap_or(false)));
        if key_esc && self.note.is_open() {
            // Esc closes the footnote preview first.
            self.note.dismiss();
        } else if key_f || (key_esc && full) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
        }
        let mut hits = Hits::default();
        egui::CentralPanel::default().show(ui, |ui| {
            if let Some((text, since)) = &self.message {
                let left = MESSAGE_TIME.saturating_sub(since.elapsed());
                if left.is_zero() {
                    self.message = None;
                } else {
                    ui.colored_label(ui.visuals().warn_fg_color, text);
                    ui.ctx().request_repaint_after(left);
                }
            }
            let Some(book) = &self.book else {
                ui.centered_and_justified(|ui| ui.label("Drop an EPUB file here."));
                return;
            };
            // The wheel is left to `scroll::Glide`.
            let source = egui::scroll_area::ScrollSource { mouse_wheel: false, ..Default::default() };
            let mut area = egui::ScrollArea::vertical().id_salt(self.opened).auto_shrink([false, false]).scroll_source(source);
            if let Some(offset) = self.glide.step(ui.ctx(), self.note.holds_wheel(ui.ctx())) {
                area = area.vertical_scroll_offset(offset);
            }
            let out = area.show(ui, |ui| {
                // Page zoom: the column grows and shrinks with the text, never wider than the window.
                let body = self.size.round();
                let width = (WIDTH * body / BODY_SIZE).min(ui.available_width());
                if (width - self.width).abs() > 0.5 {
                    self.width = width;
                    self.heights.fill(0.0);
                    self.restore = Some(self.top);
                }
                let mut restore = self.restore.take();
                if restore.is_none() {
                    if let Some((block, left)) = self.settle {
                        restore = Some(block);
                        self.settle = (left > 1).then_some((block, left - 1));
                        ui.ctx().request_repaint();
                    }
                }
                let margin = (ui.available_width() - width) / 2.0;
                ui.horizontal_top(|ui| {
                    ui.add_space(margin);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.y = body * PARAGRAPH;
                        let first = show_blocks(ui, book, &mut self.heights, &mut self.textures, body, restore, &mut hits);
                        // In a restore frame the view has not moved yet: keep the old value.
                        if restore.is_none() {
                            self.top = first;
                        }
                    });
                });
            });
            self.glide.follow(out.state.clamped_offset().y, out.content_size.y, out.inner_rect);
            let colors = theme::colors(TEXT_PCT, BACK_PCT);
            self.note.update(ui.ctx(), book, hits.call, out.state.clamped_offset().y, self.size.round(), LINE, &colors);
            // Zoom percentage, top right, left of the scroll bar.
            if let Some(since) = self.zoom_shown {
                let left = ZOOM_SHOWN.saturating_sub(since.elapsed());
                if left.is_zero() {
                    self.zoom_shown = None;
                } else {
                    let colors = theme::colors(TEXT_PCT, BACK_PCT);
                    let text = format!("{}%", (self.size.round() / BODY_SIZE * 100.0).round());
                    let painter = ui.painter();
                    let galley = painter.layout_no_wrap(text, egui::FontId::proportional(20.0), colors.fg);
                    let pad = egui::vec2(10.0, 5.0);
                    let at = out.inner_rect.right_top() + egui::vec2(-(scroll::BAR_WIDTH + 12.0) - galley.size().x - 2.0 * pad.x, 12.0);
                    let rect = egui::Rect::from_min_size(at, galley.size() + 2.0 * pad);
                    painter.rect_filled(rect, 6.0, colors.ui);
                    painter.galley(rect.min + pad, galley, colors.fg);
                    ui.ctx().request_repaint_after(left);
                }
            }
        });
        if let Some(link) = hits.click {
            let ctx = ui.ctx().clone();
            self.follow(&ctx, link);
        }
    }
}

fn main() -> eframe::Result {
    let vb = egui::ViewportBuilder::default()
        .with_title("rsbk")
        .with_inner_size([1000.0, 700.0])
        .with_min_inner_size([360.0, 500.0])
        .with_drag_and_drop(true);
    let mut wgpu_cfg = eframe::egui_wgpu::WgpuConfiguration::default();
    // DX12 only: the other wgpu backends are not compiled in (Cargo.toml)
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(c) = &mut wgpu_cfg.wgpu_setup {
        c.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
    }
    let opts = eframe::NativeOptions { viewport: vb, wgpu_options: wgpu_cfg, ..Default::default() };
    eframe::run_native(
        "rsbk",
        opts,
        Box::new(|cc| {
            cc.egui_ctx.options_mut(|o| {
                o.input_options.line_scroll_speed = scroll::WHEEL_STEP;
                // Ctrl + wheel: about 1.2x per notch at the step above.
                o.input_options.scroll_zoom_speed = 1.0 / 600.0;
            });
            cc.egui_ctx.all_styles_mut(|s| s.spacing.scroll.bar_width = scroll::BAR_WIDTH);
            fonts::load(&cc.egui_ctx, false);
            let c = theme::colors(TEXT_PCT, BACK_PCT);
            let mut v = egui::Visuals::dark();
            v.panel_fill = c.bg;
            v.window_fill = c.ui;
            v.extreme_bg_color = c.bg;
            v.widgets.noninteractive.fg_stroke.color = c.fg;
            v.hyperlink_color = c.link;
            v.selection.bg_fill = theme::SELECTION;
            v.selection.stroke.color = theme::SELECTION_TEXT;
            cc.egui_ctx.set_visuals(v);
            let mut app = App { size: BODY_SIZE, ..App::default() };
            // "Open with" / file dragged onto the exe.
            if let Some(path) = std::env::args_os().nth(1) {
                app.open(&cc.egui_ctx, Path::new(&path));
            }
            Ok(Box::new(app))
        }),
    )
}
