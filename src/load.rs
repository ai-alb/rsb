//! Opening a book in two steps: the chapters around the saved place at once, the whole book on another thread
//! (design D2). The whole book then replaces the partial one and the reading place stays.

use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

use eframe::egui;

use crate::panels::block_at;
use crate::{epub, fonts, look, pictures, App, SETTLE};

/// The whole book, when its thread is done.
pub type Rest = Receiver<Result<epub::Book, &'static str>>;

impl App {
    pub fn open(&mut self, ctx: &egui::Context, path: &Path) {
        self.save();
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        let path = path.as_path();
        let near = self.saved_place(&path.to_string_lossy());
        let result = std::fs::read(path)
            .map_err(|e| format!("Cannot read file: {e}"))
            .and_then(|data| epub::open(&data, near).map(|book| (book, data)).map_err(str::to_owned));
        match result {
            Ok((book, data)) => {
                self.cjk(ctx, &book);
                let title = if book.title.is_empty() { "rsbk".to_owned() } else { format!("{} - rsbk", book.title) };
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
                self.message = (book.failed > 0).then(|| (format!("{} chapter(s) could not be read.", book.failed), Instant::now()));
                self.heights = vec![0.0; book.blocks.len()];
                self.opened = self.opened.wrapping_add(1);
                self.spoken = None;
                self.top = 0;
                self.into = 0.0;
                self.hold = None;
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
                // A book still on its way for the file opened before is dropped with its channel.
                self.rest = book.partial.then(|| read_whole(ctx, data));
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

    /// (spine position, chapter) to read first. None: read the whole book (a place saved before v0.57).
    fn saved_place(&self, path: &str) -> Option<(usize, usize)> {
        let Some(db) = &self.db else { return Some((0, 0)) };
        match db.place(path) {
            Ok(None) | Ok(Some((0, None))) => Some((0, 0)),
            Ok(Some((chapter, spine))) => spine.map(|s| (s.max(0) as usize, chapter.max(0) as usize)),
            // The same database error is reported by `remember`.
            Err(_) => None,
        }
    }

    /// Loads the CJK font the first time a book needs it.
    fn cjk(&mut self, ctx: &egui::Context, book: &epub::Book) {
        if !self.cjk_loaded && (fonts::needs_cjk(&book.title) || book.blocks.iter().any(|b| fonts::needs_cjk(&b.text))) {
            self.cjk_loaded = fonts::load(ctx, true, look::font());
            // The new font works from the next frame: the blocks are laid out again then.
            self.fonts_new = true;
        }
    }

    /// Call once per frame: puts the whole book in place of the partial one when it has arrived.
    pub fn take_rest(&mut self, ctx: &egui::Context) {
        let Some(rest) = &self.rest else { return };
        let result = match rest.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The rest of the book could not be read."),
            Ok(result) => result,
        };
        self.rest = None;
        let full = match result {
            Ok(full) => full,
            Err(e) => {
                self.message = Some((e.to_owned(), Instant::now()));
                return;
            }
        };
        let Some(part) = &self.book else { return };
        // Block `i` of the partial book is block `i + by` of the whole one.
        let by = block_at(&full, part.first_chapter as i64, 0);
        let mut heights = vec![0.0; full.blocks.len()];
        for (to, from) in heights.iter_mut().skip(by).zip(&self.heights) {
            *to = *from;
        }
        self.heights = heights;
        self.cjk(ctx, &full);
        if full.failed > 0 {
            self.message = Some((format!("{} chapter(s) could not be read.", full.failed), Instant::now()));
        }
        // A jump still on its way keeps its target; else the place on screen stays, line for line.
        match self.restore.or(self.settle.map(|(block, _)| block)) {
            Some(target) => self.top = target + by,
            None => {
                self.top += by;
                self.hold = Some(self.into);
            }
        }
        for block in &mut self.history {
            *block += by;
        }
        self.restore = Some(self.top);
        self.settle = Some((self.top, SETTLE));
        // Differs from the top, so the place is written in this frame.
        self.saved = usize::MAX;
        self.glide.stop();
        // The offset is about to move by all the text put in above: not a scroll, so the bar stays as it is.
        self.bar_input = None;
        // These hold block, link or picture numbers of the partial book.
        self.galleys.clear();
        self.textures.clear();
        self.note.dismiss();
        self.search.rerun();
        self.thumbnail(&full);
        self.book = Some(full);
        self.refresh_recents();
        ctx.request_repaint();
    }

    /// Stores the cover of the open book if it has none yet.
    fn thumbnail(&mut self, book: &epub::Book) {
        let (Some(db), Some(path)) = (&self.db, &self.path) else { return };
        let done = db.opened(path, &book.title).and_then(|(_, thumb)| {
            if thumb.as_deref().is_none_or(pictures::outdated) {
                if let Some(png) = book.cover.as_deref().and_then(pictures::thumbnail) {
                    db.set_thumb(path, &png)?;
                }
            }
            Ok(())
        });
        if let Err(e) = done {
            self.message = Some((format!("Cannot use the database: {e}"), Instant::now()));
        }
    }
}

/// Reads the whole book on its own thread and wakes the window when done.
fn read_whole(ctx: &egui::Context, data: Vec<u8>) -> Rest {
    let (send, receive) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        // Fails only when another book was opened meanwhile.
        let _ = send.send(epub::open(&data, None));
        ctx.request_repaint();
    });
    receive
}
