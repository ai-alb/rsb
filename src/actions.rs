//! Book session: opening a book, the reading position, the recent books, links, the file dialog.

use std::path::Path;
use std::time::Instant;

use eframe::egui;

use crate::panels::{block_at, position};
use crate::{db, epub, fonts, look, pictures, recents, theme, App, HISTORY, START_SIZE};

impl App {
    pub fn open(&mut self, ctx: &egui::Context, path: &Path) {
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
                    // The new font works from the next frame: the blocks are laid out again then.
                    self.fonts_new = true;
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
                self.galleys.clear();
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
    pub fn remember(&mut self, book: &epub::Book) -> usize {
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
    pub fn save(&mut self) {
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
    pub fn refresh_recents(&mut self) {
        let Some(db) = &self.db else { return };
        match db.list() {
            Ok(list) => self.recents.set(list),
            Err(e) => self.message = Some((format!("Cannot read the recent books: {e}"), Instant::now())),
        }
    }

    pub fn recents_action(&mut self, ctx: &egui::Context, action: recents::Action) {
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
                    self.galleys.clear();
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
    pub fn follow(&mut self, ctx: &egui::Context, link: usize) {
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
    pub fn go(&mut self, ctx: &egui::Context, block: usize) {
        if self.history.len() >= HISTORY {
            self.history.remove(0);
        }
        self.history.push(self.top);
        self.jump(ctx, block);
    }

    /// Asks for an EPUB file and opens it.
    pub fn pick(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new().add_filter("EPUB", &["epub"]).pick_file() {
            self.open(ctx, &path);
        }
    }
}
