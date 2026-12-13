#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod bar;
mod contents;
mod css;
mod db;
mod display;
mod epub;
mod fonts;
mod icons;
mod inline;
mod keys;
mod left;
mod library;
mod look;
mod marks;
mod note;
mod pictures;
mod prefs;
mod recents;
mod scroll;
mod search;
mod settings;
mod sidebar;
mod theme;
mod view;
mod walk;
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
/// Shortest time between frames that only follow the moving mouse (about 30 a second).
const MOVE_FRAME: Duration = Duration::from_millis(33);
/// The reading position is written at most this often (and on exit).
const SAVE_EVERY: Duration = Duration::from_secs(1);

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
    /// Start of the previous frame.
    last_frame: Option<Instant>,
    /// None: the database could not be opened.
    db: Option<db::Db>,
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
    /// Note call-out under the pointer (nearest one).
    call: Option<note::Hit>,
}

type Textures = HashMap<usize, Option<egui::TextureHandle>>;
/// Above this many textures, those off screen are dropped.
const TEXTURE_KEEP: usize = 24;

impl App {
    fn open(&mut self, ctx: &egui::Context, path: &Path) {
        self.save();
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        let path = path.as_path();
        let result = std::fs::read(path)
            .map_err(|e| format!("Cannot read file: {e}"))
            .and_then(|data| epub::open(&data).map_err(str::to_owned));
        match result {
            Ok(book) => {
                if !self.cjk_loaded && (fonts::needs_cjk(&book.title) || book.blocks.iter().any(|b| fonts::needs_cjk(&b.text))) {
                    self.cjk_loaded = fonts::load(ctx, true, look::font());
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
                self.show_recents = false;
                self.library = false;
                self.note.dismiss();
                self.search.reset();
                self.path = Some(path.to_string_lossy().into_owned());
                self.load_bookmarks();
                let top = self.remember(&book);
                self.book = Some(book);
                self.saved = top;
                if top > 0 {
                    self.top = top;
                    self.jump(ctx, top);
                }
                self.refresh_recents();
            }
            Err(e) => self.message = Some((e, Instant::now())),
        }
    }
}

impl App {
    /// Adds the book to the recent list, with its cover. Returns the block it was left at.
    fn remember(&mut self, book: &epub::Book) -> usize {
        let (Some(db), Some(path)) = (&self.db, &self.path) else { return 0 };
        let found = db.opened(path, &book.title).and_then(|(position, thumb)| {
            if thumb.as_deref().is_none_or(pictures::outdated) {
                if let Some(png) = book.cover.as_deref().and_then(pictures::thumbnail) {
                    db.set_thumb(path, &png)?;
                }
            }
            Ok(position)
        });
        match found {
            Ok((chapter, block)) => block_at(book, chapter, block),
            Err(e) => {
                self.message = Some((format!("Cannot use the database: {e}"), Instant::now()));
                0
            }
        }
    }

    /// Writes the reading position of the open book.
    fn save(&mut self) {
        let (Some(db), Some(path), Some(book)) = (&self.db, &self.path, &self.book) else { return };
        let (chapter, block) = position(book, self.top);
        let percent = self.top * 100 / book.blocks.len().saturating_sub(1).max(1);
        if let Err(e) = db.save(path, chapter, block, percent as i64) {
            self.message = Some((format!("Cannot save the reading position: {e}"), Instant::now()));
        }
        self.saved = self.top;
        self.saved_at = Some(Instant::now());
    }

    /// Reads the recent list again.
    fn refresh_recents(&mut self) {
        let Some(db) = &self.db else { return };
        match db.list() {
            Ok(list) => self.recents.set(list),
            Err(e) => self.message = Some((format!("Cannot read the recent books: {e}"), Instant::now())),
        }
    }

    fn recents_action(&mut self, ctx: &egui::Context, action: recents::Action) {
        let done = match action {
            recents::Action::Pick => {
                self.pick(ctx);
                return;
            }
            recents::Action::Open(path) => {
                // The open book picked in the library: back to it, without reading the file again.
                if self.library && self.book.is_some() && self.path.as_deref() == Some(path.as_str()) {
                    self.library = false;
                    ctx.request_repaint();
                } else {
                    self.open(ctx, Path::new(&path));
                }
                return;
            }
            recents::Action::Back => {
                self.library = false;
                ctx.request_repaint();
                return;
            }
            recents::Action::Forget(path) => self.db.as_ref().map(|db| db.forget(&path)),
            recents::Action::Clear => self.db.as_ref().map(|db| db.clear()),
            recents::Action::ClearCovers => self.db.as_ref().map(|db| db.clear_thumbs()),
            recents::Action::Settings => {
                self.prefs.toggle();
                ctx.request_repaint();
                return;
            }
            recents::Action::OpenFolder => {
                if let Err(e) = std::process::Command::new("explorer").arg(db::Db::folder()).spawn() {
                    self.message = Some((format!("Cannot open the data folder: {e}"), Instant::now()));
                }
                return;
            }
            recents::Action::ResetSettings => {
                // Every setting back to its default; `keep_settings` writes them to the database.
                look::reset();
                self.size = START_SIZE;
                self.sidebar.width = None;
                self.recents.grid = true;
                self.recents.scale = 1.0;
                self.cjk_loaded = fonts::load(ctx, self.cjk_loaded, look::font());
                theme::apply(ctx);
                if self.book.is_some() {
                    self.fonts_new = true;
                    self.heights.fill(0.0);
                    self.restore = Some(self.top);
                    self.glide.stop();
                }
                ctx.request_repaint();
                return;
            }
        };
        if let Some(Err(e)) = done {
            self.message = Some((format!("Cannot change the recent books: {e}"), Instant::now()));
        }
        self.refresh_recents();
        ctx.request_repaint();
    }

    /// A click on link `link` of the open book.
    fn follow(&mut self, ctx: &egui::Context, link: usize) {
        let Some(book) = &self.book else { return };
        match book.links.get(link) {
            Some(epub::Link::Block(block, _)) => {
                let block = *block;
                self.go(ctx, block);
            }
            Some(epub::Link::Url(url)) => {
                // No shell: the address is one argument. `epub::classify` lets only http, https and mailto through.
                let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url.as_str()]).spawn();
            }
            _ => self.message = Some(("Link target not available.".to_owned(), Instant::now())),
        }
    }

    /// Jumps to `block` and remembers where it came from (Back).
    fn go(&mut self, ctx: &egui::Context, block: usize) {
        if self.history.len() >= HISTORY {
            self.history.remove(0);
        }
        self.history.push(self.top);
        self.jump(ctx, block);
    }

    /// Asks for an EPUB file and opens it.
    fn pick(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new().add_filter("EPUB", &["epub"]).pick_file() {
            self.open(ctx, &path);
        }
    }

    /// Reads the bookmarks of the open book.
    fn load_bookmarks(&mut self) {
        self.bookmarks.clear();
        let (Some(db), Some(path)) = (&self.db, &self.path) else { return };
        match db.bookmarks(path) {
            Ok(list) => self.bookmarks = list,
            Err(e) => self.message = Some((format!("Cannot read the bookmarks: {e}"), Instant::now())),
        }
    }

    /// A press on the bookmark: the icon and the bookmarks panel show at once, the database write follows two frames
    /// later (the write is slow).
    fn toggle_bookmark(&mut self, ctx: &egui::Context) {
        let Some(book) = &self.book else { return };
        if self.bookmark_todo.is_some() {
            return;
        }
        let (chapter, block) = position(book, self.top);
        let held = self.bookmarks.iter().any(|m| m.chapter == chapter && m.block == block);
        self.flash = Some((Instant::now(), if held { bar::Flash::Removed } else { bar::Flash::Added }));
        self.sidebar.pop_bookmarks();
        self.bookmark_todo = Some(0);
        ctx.request_repaint();
    }

    /// Bookmarks the first block on screen, or removes the bookmark there.
    fn write_bookmark(&mut self) {
        let (Some(db), Some(path), Some(book)) = (&self.db, &self.path, &self.book) else { return };
        let (chapter, block) = position(book, self.top);
        let title = sidebar::Sidebar::current(book, self.top).map_or_else(|| format!("Chapter {}", chapter + 1), |i| book.toc[i].title.clone());
        let percent = self.top * 100 / book.blocks.len().saturating_sub(1).max(1);
        let added = db.toggle_bookmark(path, chapter, block, &title, &marks::snippet(book, self.top), percent as i64);
        // The icon keeps its start time.
        let at = self.flash.map_or_else(Instant::now, |(at, _)| at);
        match added {
            Ok(true) => {}
            Ok(false) => self.flash = Some((at, bar::Flash::Failed)),
            Err(e) => {
                self.flash = Some((at, bar::Flash::Failed));
                self.message = Some((format!("Cannot save the bookmark: {e}"), Instant::now()));
            }
        }
        self.load_bookmarks();
    }

    /// Something was clicked in the left panel.
    fn side_action(&mut self, ctx: &egui::Context, action: sidebar::Action) {
        let done = match action {
            sidebar::Action::Go(block) => {
                self.sidebar.open = false;
                self.go(ctx, block);
                return;
            }
            sidebar::Action::GoBookmark(i) => {
                let target = self.book.as_ref().zip(self.bookmarks.get(i)).map(|(book, m)| block_at(book, m.chapter, m.block));
                if let Some(block) = target {
                    self.sidebar.open = false;
                    self.go(ctx, block);
                }
                return;
            }
            sidebar::Action::DeleteBookmark(id) => self.db.as_ref().map(|db| db.delete_bookmark(id)),
            sidebar::Action::ClearBookmarks => self.db.as_ref().zip(self.path.as_ref()).map(|(db, path)| db.clear_bookmarks(path)),
        };
        if let Some(Err(e)) = done {
            self.message = Some((format!("Cannot change the bookmarks: {e}"), Instant::now()));
        }
        self.load_bookmarks();
    }

    /// Opens or closes the search panel.
    fn toggle_search(&mut self) {
        if self.book.is_none() {
            self.message = Some(("Open a book first.".to_owned(), Instant::now()));
        } else {
            self.search.toggle();
            // Opening the search hides the display settings (html `openSearch`).
            if self.search.open {
                self.display.open = false;
            }
        }
    }

    /// The search asked to show a hit: Back keeps the place the search started from.
    fn search_action(&mut self, ctx: &egui::Context, action: search::Action) {
        let search::Action::Goto { block, push } = action;
        if push {
            self.go(ctx, block);
        } else {
            self.jump(ctx, block);
        }
    }

    /// Shows or hides the recent books.
    fn toggle_recents(&mut self) {
        self.show_recents = !self.show_recents;
        if self.show_recents {
            self.note.dismiss();
            self.glide.stop();
            self.save();
            self.refresh_recents();
        }
    }

    /// The library (or the start page) is on screen: no bar, no panels, no book keys.
    fn on_shelf(&self) -> bool {
        self.library || self.book.is_none()
    }

    /// Shows the library over the open book.
    fn open_library(&mut self) {
        self.save();
        self.refresh_recents();
        self.note.dismiss();
        self.glide.stop();
        self.search.close();
        self.display.open = false;
        self.sidebar.open = false;
        self.show_recents = false;
        // The bar is in view again on return.
        self.bar_hidden = false;
        self.bar_gone = 0.0;
        self.bar_eased = 0.0;
        self.library = true;
    }

    /// Brings `block` to the top.
    fn jump(&mut self, ctx: &egui::Context, block: usize) {
        self.restore = Some(block);
        self.settle = Some((block, SETTLE));
        self.glide.stop();
        ctx.request_repaint();
    }
}

/// Where block `top` is, as (chapter, block in chapter): this survives books read by a newer parser better
/// than one block number.
fn position(book: &epub::Book, top: usize) -> (i64, i64) {
    let (mut chapter, mut start) = (0, 0);
    for (i, block) in book.blocks.iter().enumerate().take(top + 1) {
        if block.chapter_start && i > 0 {
            chapter += 1;
            start = i;
        }
    }
    (chapter, top.saturating_sub(start) as i64)
}

/// The block at a saved (chapter, block in chapter), kept inside that chapter.
fn block_at(book: &epub::Book, chapter: i64, block: i64) -> usize {
    let starts: Vec<usize> = book.blocks.iter().enumerate().filter(|(i, b)| *i == 0 || b.chapter_start).map(|(i, _)| i).collect();
    let n = (chapter.max(0) as usize).min(starts.len().saturating_sub(1));
    let start = starts.get(n).copied().unwrap_or(0);
    let end = starts.get(n + 1).copied().unwrap_or(book.blocks.len());
    (start + block.max(0) as usize).min(end.saturating_sub(1))
}

impl eframe::App for App {
    fn on_exit(&mut self) {
        self.save();
        self.save_settings();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // A mouse moving over the window asks for a frame per move. Nothing but hover depends on those: wait, so
        // that moves pile up and fewer frames are drawn (less CPU and GPU).
        let only_moves = ui.input(|i| {
            !i.raw.events.is_empty() && !i.pointer.any_down() && i.raw.events.iter().all(|e| matches!(e, egui::Event::PointerMoved(_) | egui::Event::MouseMoved(_)))
        });
        if only_moves && !self.glide.active() {
            if let Some(last) = self.last_frame {
                std::thread::sleep(MOVE_FRAME.saturating_sub(last.elapsed()));
            }
        }
        self.last_frame = Some(Instant::now());
        let dropped = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(path) = dropped {
            let ctx = ui.ctx().clone();
            self.open(&ctx, &path);
        }
        let zoom = ui.input(|i| i.zoom_delta());
        if zoom != 1.0 && !self.on_shelf() {
            self.zoom_shown = Some(Instant::now());
            let before = self.size.round();
            self.size = (self.size * zoom).clamp(*SIZE_RANGE.start(), *SIZE_RANGE.end());
            if self.size.round() != before {
                self.heights.fill(0.0);
                self.restore = Some(self.top);
                self.glide.stop();
            }
        }
        // Keys are shortcuts only while no text box has the keyboard (the contents filter) and no key is being chosen in
        // the settings window. Which key does what is `keys.rs` (the user changes them).
        let typing = ui.ctx().egui_wants_keyboard_input() || self.prefs.capturing();
        let key = |action: keys::Action| !typing && ui.input(|i| keys::pressed(i, action));
        let (k_contents, k_bookmark, k_search, k_next, k_prev) = (key(keys::Action::Contents), key(keys::Action::Bookmark), key(keys::Action::Search), key(keys::Action::NextHit), key(keys::Action::PrevHit));
        let (k_back, k_recents, k_full, k_quit, k_settings) = (key(keys::Action::Back), key(keys::Action::Recents), key(keys::Action::Fullscreen), key(keys::Action::Quit), key(keys::Action::Settings));
        // Recent books over the open book, the contents panel.
        if !self.on_shelf() && k_recents {
            self.toggle_recents();
        }
        if !self.on_shelf() && k_contents {
            self.sidebar.toggle();
        }
        // Quit: saves, then closes the window.
        if k_quit {
            self.save();
            self.save_settings();
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if k_settings {
            self.prefs.toggle();
        }
        // Search: opens the panel. Next hit / previous hit while the panel is open.
        if !self.on_shelf() && k_search {
            self.search.open_panel_if(self.book.is_some());
            if self.search.open {
                self.display.open = false;
            }
        }
        let mut found = None;
        if self.search.open && (k_next || k_prev) {
            found = self.search.next(if k_prev { -1 } else { 1 }, self.top);
        }
        if !self.on_shelf() && k_bookmark {
            let ctx = ui.ctx().clone();
            self.toggle_bookmark(&ctx);
        }
        // The icon was drawn: now the write.
        match self.bookmark_todo {
            Some(0) => {
                self.bookmark_todo = Some(1);
                ui.ctx().request_repaint();
            }
            Some(_) => {
                self.bookmark_todo = None;
                self.write_bookmark();
            }
            None => {}
        }
        // The bookmark button shows its result for a moment.
        let flash = self.flash.and_then(|(at, ok)| (at.elapsed() < FLASH).then_some(ok));
        match flash {
            // Frame after frame until it ends: one timed repaint was lost, the icon stayed until the pointer moved.
            Some(_) => ui.ctx().request_repaint(),
            None => self.flash = None,
        }
        // Back: its key or the mouse's back button, to where the last jump was made.
        let back = k_back || ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1));
        if back && !self.on_shelf() {
            if let Some(block) = self.history.pop() {
                let ctx = ui.ctx().clone();
                self.jump(&ctx, block);
            }
        }
        // Fullscreen: its key toggles, Esc leaves it.
        let (key_esc, full) = ui.input(|i| (i.key_pressed(egui::Key::Escape), i.viewport().fullscreen.unwrap_or(false)));
        if key_esc && self.prefs.escape() {
            // Esc ended the choice of a key, or closed the settings window.
        } else if key_esc && self.library {
            self.library = false;
        } else if key_esc && self.show_recents {
            self.show_recents = false;
        } else if key_esc && self.display.open {
            self.display.open = false;
        } else if key_esc && self.search.open {
            self.search.close();
        } else if key_esc && self.sidebar.escape() {
            // Esc cleared the contents filter or closed the panel.
        } else if key_esc && self.note.is_open() {
            // Esc closes the footnote preview first.
            self.note.dismiss();
        } else if k_full || (key_esc && full) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
        }
        let shelf = self.on_shelf();
        if !shelf {
            // The library's big covers are not needed while a book is read.
            self.recents.drop_large();
        }
        let mark = self.search.mark();
        let mut hits = Hits::default();
        let mut picked = None;
        let colors = theme::now();
        let title = self.book.as_ref().map_or("rsbk", |b| if b.title.is_empty() { "rsbk" } else { b.title.as_str() });
        let percent = self.book.as_ref().map(|b| (self.top * 100 / b.blocks.len().saturating_sub(1).max(1)).min(100));
        let left = self.book.as_ref().and_then(|b| left::minutes(b, self.top));
        let state = bar::State { title, percent, left, contents_open: self.sidebar.open && !self.sidebar.peek && !self.sidebar.popping(), recents_open: self.show_recents, search_open: self.search.open, display_open: self.display.open, settings_open: self.prefs.open, theme: look::theme(), has_recents: !self.recents.list.is_empty(), flash };
        // Slide the bar: the book gives or takes the room, and keeps its text where it is.
        let aim = if self.bar_hidden && self.book.is_some() { 1.0 } else { 0.0 };
        let step = ui.input(|i| i.stable_dt).min(0.05) / BAR_SLIDE;
        self.bar_gone = if aim > self.bar_gone { (self.bar_gone + step).min(aim) } else { (self.bar_gone - step).max(aim) };
        if (self.bar_gone - aim).abs() > f32::EPSILON {
            ui.ctx().request_repaint();
        }
        let eased = self.bar_gone * self.bar_gone * (3.0 - 2.0 * self.bar_gone);
        let room = (self.bar_eased - eased) * bar::HEIGHT;
        self.bar_eased = eased;
        let top_bar = self.icons.as_ref().filter(|_| !shelf).map(|icons| bar::show(ui, icons, &colors, &state, eased)).unwrap_or_default();
        let pressed = top_bar.press;
        if !shelf {
            self.sidebar.hover(ui.ctx(), top_bar.contents);
        }
        let changed = self.display.show(ui.ctx(), top_bar.bottom, &mut self.size, &mut self.sidebar.width, &colors);
        if changed.font {
            self.cjk_loaded = fonts::load(ui.ctx(), self.cjk_loaded, look::font());
            self.fonts_new = true;
            ui.ctx().request_repaint();
        }
        if changed.layout || (self.fonts_new && !changed.font) {
            // A new font is measured in the frame after it was loaded.
            self.fonts_new = changed.font;
            // The reading place stays (html `change`).
            self.heights.fill(0.0);
            self.restore = Some(self.top);
            self.glide.stop();
        }
        if changed.colors {
            theme::apply(ui.ctx());
        }
        // A press outside the recent books popup closes it (html); its own button toggles it.
        if self.show_recents {
            let at = ui.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None });
            if at.is_some_and(|p| !self.recents.popup_rect.is_some_and(|r| r.contains(p)) && !top_bar.recents.is_some_and(|r| r.contains(p))) {
                self.show_recents = false;
            }
        }
        // A press outside the display settings closes them (html `mousedown`); its own button toggles them.
        // A press while a list of the panel is open belongs to that list.
        if self.display.open && !egui::Popup::is_any_open(ui.ctx()) {
            let at = ui.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None });
            if at.is_some_and(|p| !self.display.contains(p) && !top_bar.display.is_some_and(|r| r.contains(p))) {
                self.display.open = false;
            }
        }
        // A press outside the search closes it; its own button toggles it (user 2026-12-13, html has none).
        if self.search.open {
            let at = ui.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None });
            if at.is_some_and(|p| !self.search.contains(p) && !top_bar.search.is_some_and(|r| r.contains(p))) {
                self.search.close();
            }
        }
        // A press outside the settings window closes it; the gear button toggles it.
        let gear = if shelf { self.recents.gear } else { top_bar.settings };
        if self.prefs.open {
            let at = ui.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None });
            if at.is_some_and(|p| !self.prefs.contains(p) && !gear.is_some_and(|r| r.contains(p))) {
                self.prefs.close();
            }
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
            if shelf {
                let reading = self.path.as_deref().filter(|_| self.book.is_some());
                picked = self.icons.as_ref().and_then(|icons| library::show(&mut self.recents, ui, icons, &colors, reading, self.prefs.open));
                return;
            }
            let Some(book) = self.book.as_ref() else { return };
            // The wheel is left to `scroll::Glide`.
            let source = egui::scroll_area::ScrollSource { mouse_wheel: false, ..Default::default() };
            let mut area = egui::ScrollArea::vertical().id_salt(self.opened).auto_shrink([false, false]).scroll_source(source);
            // Blocks just above the view get their real height before they scroll in.
            let mut moved = None;
            let mut shifted = room;
            if self.restore.is_none() && self.settle.is_none() && self.width > 0.0 {
                let by = view::premeasure(ui.ctx(), book, &mut self.heights, self.top, self.size.round(), self.width);
                if by != 0.0 {
                    moved = Some(self.glide.shift(by));
                    shifted += by;
                }
            }
            // The room above the book changed with the bar: the offset moves with it, so the text stays.
            if room != 0.0 {
                moved = Some(self.glide.shift(room));
            }
            if let Some(offset) = self.glide.step(ui.ctx(), self.note.holds_wheel(ui.ctx()) || self.sidebar.hovered(ui.ctx()) || self.search.hovered(ui.ctx()) || self.display.hovered(ui.ctx()) || self.prefs.hovered(ui.ctx()) || (self.show_recents && self.recents.hovered(ui.ctx()))).or(moved) {
                area = area.vertical_scroll_offset(offset);
            }
            let out = area.show(ui, |ui| {
                // Page zoom: the column grows and shrinks with the text, never wider than the window.
                let body = self.size.round();
                let width = (look::column() * body / BODY_SIZE).min(ui.available_width());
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
                        ui.spacing_mut().item_spacing.y = body * look::paragraph();
                        let first = view::show_blocks(ui, book, &mut self.heights, &mut self.textures, body, restore, mark, &mut hits);
                        // In a restore frame the view has not moved yet: keep the old value.
                        if restore.is_none() {
                            self.top = first;
                        }
                    });
                });
            });
            self.glide.follow(out.state.clamped_offset().y, out.content_size.y, out.inner_rect);
            // How far the reader scrolled this frame, not counting the shifts above.
            let y = out.state.clamped_offset().y;
            self.bar_moved = y - self.bar_y - shifted;
            self.bar_y = y;
            let colors = theme::now();
            self.note.update(ui.ctx(), book, hits.call, out.state.clamped_offset().y, self.size.round(), look::line(), &colors);
            // Zoom percentage, top right, left of the scroll bar.
            if let Some(since) = self.zoom_shown {
                let left = ZOOM_SHOWN.saturating_sub(since.elapsed());
                if left.is_zero() {
                    self.zoom_shown = None;
                } else {
                    let colors = theme::now();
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
        // The panels lie over the book.
        let mut side = None;
        if let Some(icons) = self.icons.as_ref().filter(|_| !shelf) {
            side = self.sidebar.show(ui.ctx(), top_bar.visible, self.book.as_ref(), self.top, &self.bookmarks, icons, &colors);
            if self.show_recents {
                let current = self.path.as_deref().filter(|_| self.book.is_some());
                picked = picked.or(self.recents.popup(ui.ctx(), icons, &colors, top_bar.bottom, current));
            }
        }
        if let Some(book) = self.book.as_ref().filter(|_| !shelf) {
            found = self.search.show(ui.ctx(), top_bar.bottom, book, self.top, &colors).or(found);
        }
        if !self.show_recents {
            self.recents.popup_rect = None;
        }
        // The settings window lies over everything, the library too, its right edge under the gear. In the book the
        // bar may have slid away: the window keeps its place.
        let screen = ui.ctx().content_rect();
        let corner = match (shelf, self.recents.gear) {
            (true, Some(gear)) => egui::pos2(gear.right(), gear.bottom() + 6.0),
            _ => egui::pos2(top_bar.settings.map_or(screen.right() - 14.0, |r| r.right()), top_bar.bottom + 6.0),
        };
        match self.icons.as_ref().and_then(|icons| self.prefs.show(ui.ctx(), corner, icons, &colors)) {
            Some(prefs::Request::Keys) => self.save_keys(),
            Some(prefs::Request::Library(action)) => picked = Some(action),
            None => {}
        }
        if let Some(action) = picked {
            let ctx = ui.ctx().clone();
            self.recents_action(&ctx, action);
        }
        // Bar autohide (html 2258-2269). A scroll down after input hides it, a scroll up, the top of the book or the
        // pointer near the top shows it. Not while the pointer is on the bar or the display settings are open.
        let (input, pointer, moving) = ui.input(|i| {
            let input = i.events.iter().any(|e| {
                matches!(e, egui::Event::MouseWheel { .. } | egui::Event::Key { pressed: true, .. } | egui::Event::Touch { .. } | egui::Event::PointerButton { pressed: true, .. })
            });
            (input, i.pointer.hover_pos(), i.pointer.delta() != egui::Vec2::ZERO)
        });
        if input {
            self.bar_input = Some(Instant::now());
        }
        let on_bar = pointer.is_some_and(|p| p.y < top_bar.bottom);
        if shelf || self.bar_y < 40.0 {
            self.bar_hidden = false;
        } else if self.bar_input.is_some_and(|at| at.elapsed() < BAR_INPUT) && self.bar_moved.abs() > 4.0 {
            if self.bar_moved < 0.0 {
                self.bar_hidden = false;
            } else if !self.display.open && !on_bar {
                self.bar_hidden = true;
            }
        }
        if moving && pointer.is_some_and(|p| p.y < 36.0) {
            self.bar_hidden = false;
        }
        match pressed {
            // A click on the button while the panel is only peeking keeps it open.
            Some(bar::Press::Contents) => {
                if self.sidebar.peek {
                    self.sidebar.peek = false;
                } else {
                    self.sidebar.toggle();
                }
            }
            Some(bar::Press::Bookmark) => {
                let ctx = ui.ctx().clone();
                self.toggle_bookmark(&ctx);
            }
            Some(bar::Press::Open) => {
                let ctx = ui.ctx().clone();
                self.pick(&ctx);
            }
            Some(bar::Press::Library) => {
                self.open_library();
                ui.ctx().request_repaint();
            }
            Some(bar::Press::Recents) => self.toggle_recents(),
            Some(bar::Press::Search) => self.toggle_search(),
            // Dark, Normal, Bright, Dark (html `qth`).
            Some(bar::Press::Theme) => {
                look::set_theme((look::theme() + 1) % look::THEMES.len());
                theme::apply(ui.ctx());
            }
            // The display button always closes the search first (html `#bs` click).
            Some(bar::Press::Display) => {
                self.search.close();
                self.display.open = !self.display.open;
            }
            Some(bar::Press::Settings) => self.prefs.toggle(),
            None => {}
        }
        if let Some(action) = found {
            let ctx = ui.ctx().clone();
            self.search_action(&ctx, action);
        }
        if let Some(action) = side {
            let ctx = ui.ctx().clone();
            self.side_action(&ctx, action);
        }
        if self.book.is_some() && self.top != self.saved {
            let wait = self.saved_at.map_or(Duration::ZERO, |t| SAVE_EVERY.saturating_sub(t.elapsed()));
            if wait.is_zero() {
                self.save();
            } else {
                ui.ctx().request_repaint_after(wait);
            }
        }
        self.keep_settings(ui.ctx());
        if let Some(link) = hits.click {
            let ctx = ui.ctx().clone();
            self.follow(&ctx, link);
        }
    }
}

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
