//! Bookmarks, the left panel, search, recents and library switches, jumps, and the saved place of a block.

use std::time::Instant;

use eframe::egui;

use crate::{bar, epub, marks, search, sidebar, App, SETTLE};

impl App {
    /// Reads the bookmarks of the open book.
    pub fn load_bookmarks(&mut self) {
        self.bookmarks.clear();
        let (Some(db), Some(path)) = (&self.db, &self.path) else { return };
        match db.bookmarks(path) {
            Ok(list) => self.bookmarks = list,
            Err(e) => self.message = Some((format!("Cannot read the bookmarks: {e}"), Instant::now())),
        }
    }

    /// A press on the bookmark: the icon and the bookmarks panel show at once, the database write follows two frames
    /// later (the write is slow).
    pub fn toggle_bookmark(&mut self, ctx: &egui::Context) {
        let Some(book) = &self.book else { return };
        if self.bookmark_todo.is_some() {
            return;
        }
        if book.partial {
            self.message = Some(("Still loading the book.".to_owned(), Instant::now()));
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
    pub fn write_bookmark(&mut self) {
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
    pub fn side_action(&mut self, ctx: &egui::Context, action: sidebar::Action) {
        let done = match action {
            sidebar::Action::Go(block) => {
                self.sidebar.open = false;
                self.go(ctx, block);
                return;
            }
            sidebar::Action::GoBookmark(i) => {
                if self.book.as_ref().is_some_and(|b| b.partial) {
                    self.message = Some(("Still loading the book.".to_owned(), Instant::now()));
                    return;
                }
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
    pub fn toggle_search(&mut self) {
        if self.book.is_none() {
            self.message = Some(("Open a book first.".to_owned(), Instant::now()));
        } else {
            self.search.toggle();
            // Opening the search hides the display settings (html `openSearch`) and the read aloud dialog.
            if self.search.open {
                self.display.open = false;
                self.readbox.open = false;
            }
        }
    }

    /// The search asked to show a hit: Back keeps the place the search started from.
    pub fn search_action(&mut self, ctx: &egui::Context, action: search::Action) {
        let search::Action::Goto { block, push } = action;
        self.voice.give_way();
        if push {
            self.go(ctx, block);
        } else {
            self.jump(ctx, block);
        }
    }

    /// Shows or hides the recent books.
    pub fn toggle_recents(&mut self) {
        self.show_recents = !self.show_recents;
        if self.show_recents {
            self.note.dismiss();
            self.glide.stop();
            self.save();
            self.refresh_recents();
        }
    }

    /// The library (or the start page) is on screen: no bar, no panels, no book keys.
    pub fn on_shelf(&self) -> bool {
        self.library || self.book.is_none()
    }

    /// Shows the library over the open book.
    pub fn open_library(&mut self) {
        // Reading pauses: the library is no place for it (`give_way`, as for a jump).
        self.voice.give_way();
        self.save();
        self.refresh_recents();
        self.note.dismiss();
        self.glide.stop();
        self.search.close();
        self.display.open = false;
        self.readbox.open = false;
        self.sidebar.open = false;
        self.show_recents = false;
        // The bar is in view again on return.
        self.bar_hidden = false;
        self.bar_gone = 0.0;
        self.bar_eased = 0.0;
        self.library = true;
    }

    /// Brings `block` to the top.
    pub fn jump(&mut self, ctx: &egui::Context, block: usize) {
        self.restore = Some(block);
        self.hold = None;
        self.settle = Some((block, SETTLE));
        self.glide.stop();
        ctx.request_repaint();
    }
}

/// Where block `top` is in the whole book, as (chapter, block in chapter): this survives books read by a newer parser better
/// than one block number.
pub fn position(book: &epub::Book, top: usize) -> (i64, i64) {
    let (mut chapter, mut start) = (book.first_chapter as i64, 0);
    for (i, block) in book.blocks.iter().enumerate().take(top + 1) {
        if block.chapter_start && i > 0 {
            chapter += 1;
            start = i;
        }
    }
    (chapter, top.saturating_sub(start) as i64)
}

/// The block at a saved (chapter, block in chapter), kept inside that chapter.
pub fn block_at(book: &epub::Book, chapter: i64, block: i64) -> usize {
    let starts: Vec<usize> = book.blocks.iter().enumerate().filter(|(i, b)| *i == 0 || b.chapter_start).map(|(i, _)| i).collect();
    let n = (chapter.max(0) as usize).saturating_sub(book.first_chapter).min(starts.len().saturating_sub(1));
    let start = starts.get(n).copied().unwrap_or(0);
    let end = starts.get(n + 1).copied().unwrap_or(book.blocks.len());
    (start + block.max(0) as usize).min(end.saturating_sub(1))
}
