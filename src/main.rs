#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod abbr;
mod actions;
mod bar;
mod blank;
mod breaks;
mod contents;
mod copymenu;
mod css;
mod chunks;
mod clauses;
mod db;
mod define;
mod display;
mod entities;
mod epub;
mod fonts;
mod frame;
mod g2p;
mod icons;
mod inline;
mod keys;
mod lexicon;
mod left;
mod library;
mod load;
mod look;
mod marks;
mod names;
mod numbers;
mod onnxpatch;
mod note;
mod panels;
mod phonemize;
mod pictures;
mod prefs;
mod pron;
mod pronbox;
mod pronfile;
mod pronpaste;
mod pronscan;
mod pronuse;
mod recents;
mod scroll;
mod search;
mod settings;
mod sidebar;
mod sound;
mod stress;
mod tagger;
mod theme;
mod tokens;
mod view;
mod readbox;
mod voice;
mod walk;
mod words;
mod years;
mod widgets;

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui;

/// Default text size of the old html (`DEF`); the other defaults are in `look.rs`.
const BODY_SIZE: f32 = 28.0;
/// Text size at the start (user 2026-12-13: html default 28 looked small). Zoom percent still counts from `BODY_SIZE`.
const START_SIZE: f32 = 34.0;
/// Page zoom limits as body text size: 8 px = 29 %, 84 px = 300 %.
const SIZE_RANGE: std::ops::RangeInclusive<f32> = 8.0..=84.0;
/// How long the zoom percentage stays on screen after the last zoom step.
const ZOOM_SHOWN: Duration = Duration::from_millis(1200);
/// Space above and below the line between chapters (html `.ch` padding).
const CHAPTER_END: f32 = 240.0;
const CHAPTER_HEAD: f32 = 260.0;
/// Blocks this far (points) beyond the window are measured once, so their real height is known before they scroll in
/// (a height change above the window would shift the text on screen). Measured blocks off screen cost nothing.
const NEAR: f32 = 800.0;
/// Jumps remembered for Back.
const HISTORY: usize = 100;
/// Frames a jump target is held at the top while the blocks above it are measured.
const SETTLE: u8 = 2;
/// How long the bookmark button shows its result.
const FLASH: Duration = Duration::from_millis(500);
const MESSAGE_TIME: Duration = Duration::from_secs(6);
/// The bar slides in .22 s (html `#bar` transition). It hides after a scroll down of more than 4 px within 800 ms of
/// input, shows again at the top of the book (40 px) and when the pointer moves within 36 px of the top.
const BAR_SLIDE: f32 = 0.22;
const BAR_INPUT: Duration = Duration::from_millis(800);
/// The reading position is written at most this often (and on exit).
const SAVE_EVERY: Duration = Duration::from_secs(1);
/// A database that could not be opened is tried again this often.
const DB_RETRY: Duration = Duration::from_secs(10);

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
    /// The top bar slides away while reading (html `showBar`): wanted, how far it has slid (0 in view, 1 gone), the
    /// eased value of last frame, the last wheel / key / click, and the book's scroll offset and its move this frame.
    bar_hidden: bool,
    bar_gone: f32,
    bar_eased: f32,
    bar_input: Option<Instant>,
    bar_y: f32,
    bar_moved: f32,
    /// First block on screen.
    top: usize,
    /// The characters of the open book, for the time left in the chapter.
    count: left::Count,
    /// Block to bring back to the top after a re-layout.
    restore: Option<usize>,
    /// First block on screen before each link jump, newest last (Back).
    history: Vec<usize>,
    /// Block to bring to the top again for a few frames after a jump: blocks above it get measured meanwhile.
    settle: Option<(usize, u8)>,
    /// How far the top of block `top` is above the window's top.
    into: f32,
    /// `into` to restore with the next jump target (the whole book replacing the partial one).
    hold: Option<f32>,
    /// The whole book, being read on another thread while the partial one is shown.
    rest: Option<load::Rest>,
    /// Smooth wheel scrolling.
    glide: scroll::Glide,
    /// Laid out blocks near the window.
    galleys: view::Galleys,
    /// Decoded pictures; None = could not be decoded.
    textures: Textures,
    /// Footnote preview.
    note: note::Preview,
    /// None: the database could not be opened.
    db: Option<db::Db>,
    /// When the database was last tried again (`reopen_db`).
    db_tried: Option<Instant>,
    /// Full path of the open book.
    path: Option<String>,
    /// First block on screen as last written, and when.
    saved: usize,
    saved_at: Option<Instant>,
    /// The library is shown instead of the open book.
    library: bool,
    /// The recent books list is shown over the open book.
    show_recents: bool,
    recents: recents::Panel,
    /// Contents panel (T).
    sidebar: sidebar::Sidebar,
    /// Search panel (/).
    search: search::Search,
    /// Display settings panel.
    display: display::Display,
    /// The settings window: shortcuts and library settings.
    prefs: prefs::Prefs,
    /// Right-click menu on selected text (Copy, Define).
    copy_menu: copymenu::Menu,
    /// The lookup of the menu's `LLM copy` while it runs.
    word_job: Option<std::sync::mpsc::Receiver<Result<pronscan::Scan, String>>>,
    /// Read aloud.
    voice: voice::Voice,
    /// The read aloud dialog.
    readbox: readbox::ReadBox,
    /// Reads the sample of a pronunciation rule: a voice of its own, so that the reading keeps its place.
    preview: voice::Voice,
    /// The pronunciation list panel.
    pronbox: pronbox::PronBox,
    /// The selected text asked for is for the pronunciation list, not for Define.
    add_asked: bool,
    /// The text of every block for the counts of the list, kept while its panel is open: (`opened`, texts).
    spoken: Option<(u32, std::sync::Arc<Vec<String>>)>,
    /// The sentence the view has still to bring into place (read aloud).
    reading: Option<voice::Reading>,
    /// The sentence being read, and whether it was on screen last frame: the view follows only while it is.
    read_at: Option<(usize, std::ops::Range<usize>)>,
    read_seen: bool,
    /// Bookmarks of the open book.
    bookmarks: Vec<db::Bookmark>,
    /// Hand-made settings as last written.
    stored: settings::Stored,
    /// Result of the last bookmark press, shown on the bar button for `FLASH`.
    flash: Option<(Instant, bar::Flash)>,
    /// A bookmark press waits for its database write: 0 = show the icon first, 1 = write now.
    bookmark_todo: Option<u8>,
    icons: Option<icons::Icons>,
    /// The book font was changed: egui has it from the next frame, so the blocks are measured then.
    fonts_new: bool,
}

/// What the pointer did to the text this frame.
#[derive(Default)]
struct Hits {
    /// Link clicked.
    click: Option<usize>,
    /// Text clicked beside any link: its block and byte in the block text.
    word: Option<(usize, usize)>,
    /// Note call-out under the pointer (nearest one).
    call: Option<note::Hit>,
}

type Textures = HashMap<usize, Option<egui::TextureHandle>>;
/// Above this many textures, those off screen are dropped.
const TEXTURE_KEEP: usize = 24;

fn main() -> eframe::Result {
    let mut vb = egui::ViewportBuilder::default()
        .with_title("rsbk")
        .with_inner_size([1000.0, 700.0])
        .with_min_inner_size([360.0, 500.0])
        .with_drag_and_drop(true);
    if let Some(icon) = window_icon() {
        vb = vb.with_icon(icon);
    }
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
            define::setup(&cc.egui_ctx);
            fonts::load(&cc.egui_ctx, false, 0);
            theme::apply(&cc.egui_ctx);
            let mut app = App { size: START_SIZE, icons: Some(icons::Icons::load(&cc.egui_ctx)), ..App::default() };
            match db::Db::open() {
                Ok(db) => app.db = Some(db),
                Err(e) => app.message = Some((format!("Cannot open the database: {e}"), Instant::now())),
            }
            app.load_settings();
            if look::font() != 0 {
                fonts::load(&cc.egui_ctx, false, look::font());
            }
            app.refresh_recents();
            // "Open with" / file dragged onto the exe; else the start page.
            if let Some(path) = std::env::args_os().nth(1) {
                app.open(&cc.egui_ctx, Path::new(&path));
            }
            Ok(Box::new(app))
        }),
    )
}

/// Window / taskbar icon (the exe file icon comes from `build.rs`).
fn window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory_with_format(include_bytes!("../assets/app_icon.png"), image::ImageFormat::Png).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData { rgba: img.into_raw(), width, height })
}
