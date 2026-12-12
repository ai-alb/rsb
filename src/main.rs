#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod epub;
mod fonts;

use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui;

const BODY_SIZE: f32 = 18.0;
const HEADING_SIZE: f32 = 24.0;
const COLUMN: f32 = 700.0;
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
}

impl App {
    fn open(&mut self, ctx: &egui::Context, path: &Path) {
        let result = std::fs::read(path)
            .map_err(|e| format!("Cannot read file: {e}"))
            .and_then(|data| epub::open(&data).map_err(str::to_owned));
        match result {
            Ok(book) => {
                if !self.cjk_loaded && (fonts::needs_cjk(&book.title) || book.blocks.iter().any(|b| fonts::needs_cjk(&b.text))) {
                    self.cjk_loaded = fonts::load_cjk(ctx);
                }
                let title = if book.title.is_empty() { "rsbk".to_owned() } else { format!("{} - rsbk", book.title) };
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
                self.message = (book.failed > 0).then(|| (format!("{} chapter(s) could not be read.", book.failed), Instant::now()));
                self.heights = vec![0.0; book.blocks.len()];
                self.opened = self.opened.wrapping_add(1);
                self.book = Some(book);
            }
            Err(e) => self.message = Some((e, Instant::now())),
        }
    }
}

/// Lays out only the blocks near the screen; the others reserve their height.
fn show_blocks(ui: &mut egui::Ui, blocks: &[epub::Block], heights: &mut [f32]) {
    let width = ui.available_width();
    let clip = ui.clip_rect();
    for (block, height) in blocks.iter().zip(heights.iter_mut()) {
        let size = if block.heading { HEADING_SIZE } else { BODY_SIZE };
        let guess = if *height > 0.0 {
            *height
        } else {
            let per_line = (width / (size * 0.5)).max(1.0);
            (block.text.len() as f32 / per_line).ceil().max(1.0) * size * 1.3
        };
        let top = ui.cursor().top();
        if top < clip.bottom() + 200.0 && top + guess > clip.top() - 200.0 {
            let mut text = egui::RichText::new(&block.text).size(size);
            if block.heading {
                text = text.strong();
            }
            *height = ui.add(egui::Label::new(text).wrap()).rect.height();
        } else {
            ui.allocate_space(egui::vec2(width, guess));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let dropped = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(path) = dropped {
            let ctx = ui.ctx().clone();
            self.open(&ctx, &path);
        }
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
            egui::ScrollArea::vertical().id_salt(self.opened).auto_shrink([false, false]).show(ui, |ui| {
                let width = ui.available_width().min(COLUMN);
                if (width - self.width).abs() > 0.5 {
                    self.width = width;
                    self.heights.fill(0.0);
                }
                let margin = (ui.available_width() - width) / 2.0;
                ui.horizontal_top(|ui| {
                    ui.add_space(margin);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.y = BODY_SIZE * 0.6;
                        show_blocks(ui, &book.blocks, &mut self.heights);
                    });
                });
            });
        });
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
            let mut app = App::default();
            // "Open with" / file dragged onto the exe.
            if let Some(path) = std::env::args_os().nth(1) {
                app.open(&cc.egui_ctx, Path::new(&path));
            }
            Ok(Box::new(app))
        }),
    )
}
