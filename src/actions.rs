//! Book session: the reading position, the recent books, links, the file dialog. Opening a book: `load.rs`.

use std::path::Path;
use std::time::Instant;

use eframe::egui;

use crate::panels::{block_at, position};
use crate::{db, epub, fonts, look, pictures, recents, theme, App, DB_RETRY, HISTORY, START_SIZE};

impl App {
    /// Adds the book to the recent list, with its cover. Returns the block it was left at.
    pub fn remember(&mut self, book: &epub::Book) -> usize {
        let (Some(db), Some(path)) = (&self.db, &self.path) else { return 0 };
        let found = db.opened(path, &book.title).and_then(|(position, thumb)| {
            // A partial book may not hold the cover: the whole book makes it (`load.rs`).
            if !book.partial && thumb.as_deref().is_none_or(pictures::outdated) {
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

    /// The database could not be opened: tries again, at most every `DB_RETRY`. The open book goes on the recent list then (R39).
    fn reopen_db(&mut self) {
        if self.db.is_some() || self.db_tried.is_some_and(|t| t.elapsed() < DB_RETRY) {
            return;
        }
        self.db_tried = Some(Instant::now());
        let Ok(db) = db::Db::open() else { return };
        self.db = Some(db);
        self.refresh_recents();
        self.load_bookmarks();
        if let Some(book) = self.book.take() {
            self.remember(&book);
            self.book = Some(book);
        }
        self.message = Some(("The database works again.".to_owned(), Instant::now()));
    }

    /// Writes the reading position of the open book.
    pub fn save(&mut self) {
        self.reopen_db();
        let (Some(db), Some(path), Some(book)) = (&self.db, &self.path, &self.book) else { return };
        // Nothing is written from a partial book: its percent would be wrong. The whole book is in shortly.
        if book.partial {
            return;
        }
        let (chapter, block) = position(book, self.top);
        let percent = self.top * 100 / book.blocks.len().saturating_sub(1).max(1);
        let spine = book.spine.get((chapter.max(0) as usize).saturating_sub(book.first_chapter)).map(|&s| s as i64);
        if let Err(e) = db.save(path, chapter, block, percent as i64, spine) {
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
            recents::Action::ClearChecked => {
                let text = match self.db.as_ref().map(|db| crate::pronscan::clear_checked(db)) {
                    Some(Err(e)) => e,
                    _ => "Checked words cleared.".to_owned(),
                };
                self.message = Some((text, Instant::now()));
                ctx.request_repaint();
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
            _ => {
                let text = if book.partial { "Still loading the book." } else { "Link target not available." };
                self.message = Some((text.to_owned(), Instant::now()));
            }
        }
    }

    /// Jumps to `block` and remembers where it came from (Back).
    pub fn go(&mut self, ctx: &egui::Context, block: usize) {
        if self.history.len() >= HISTORY {
            self.history.remove(0);
        }
        self.history.push(self.top);
        self.voice.give_way();
        self.jump(ctx, block);
    }

    /// Asks for an EPUB file and opens it.
    pub fn pick(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new().add_filter("EPUB", &["epub"]).pick_file() {
            self.open(ctx, &path);
        }
    }
}
