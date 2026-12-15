//! Over 500 lines on purpose: one repaint, its keys, panels and view in order stay together.
//! The frame: keys, panels, the book view and the bar, once per repaint.

use std::time::{Duration, Instant};

use eframe::egui;

use crate::{bar, copymenu, define, fonts, keys, library, look, prefs, readbox, scroll, theme, view, voice, App, Hits, BAR_INPUT, BAR_SLIDE, BODY_SIZE, FLASH, MESSAGE_TIME, SAVE_EVERY, SIZE_RANGE, ZOOM_SHOWN};

impl eframe::App for App {
    fn on_exit(&mut self) {
        self.save();
        self.save_settings();
        self.save_pron();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.take_rest(ui.ctx());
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
                self.galleys.clear();
                self.restore = Some(self.top);
                self.glide.stop();
            }
        }
        // Keys are shortcuts only while no text box has the keyboard (the contents filter) and no key is being chosen in
        // the settings window. Which key does what is `keys.rs` (the user changes them).
        let typing = ui.ctx().egui_wants_keyboard_input() || self.prefs.capturing();
        let key = |action: keys::Action| !typing && ui.input(|i| keys::pressed(i, action));
        let (k_contents, k_bookmark, k_search, k_next, k_prev) = (key(keys::Action::Contents), key(keys::Action::Bookmark), key(keys::Action::Search), key(keys::Action::NextHit), key(keys::Action::PrevHit));
        let k_define = key(keys::Action::Define);
        let k_add = key(keys::Action::AddWord);
        let k_prompt = key(keys::Action::LlmPrompt);
        let (k_read, k_stop, k_sentence_back, k_sentence_next) = (key(keys::Action::ReadAloud), key(keys::Action::StopReading), key(keys::Action::PrevSentence), key(keys::Action::NextSentence));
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
        // Read aloud (html key handler 2858-2859): R reads or pauses, Shift+R stops, [ and ] skip while it reads.
        if !self.on_shelf() && k_read {
            let ctx = ui.ctx().clone();
            self.toggle_reading(&ctx);
        }
        if k_stop {
            self.voice.stop();
        }
        if self.voice.busy() && (k_sentence_back || k_sentence_next) {
            self.voice.skip(if k_sentence_back { -1 } else { 1 });
        }
        // Define: the selected text on Google (html `D`). The add key: the selected text into the pronunciation list. egui
        // gives the text one frame after the key.
        if !self.on_shelf() && (k_define || k_add) {
            self.add_asked = k_add;
            define::ask(ui.ctx());
        }
        if !self.on_shelf() && k_prompt {
            self.copy_prompt(ui.ctx());
        }
        if let Some(text) = define::answer(ui.ctx()) {
            let text = self.clean_selection(&text);
            if std::mem::take(&mut self.add_asked) {
                if let Some(word) = self.add_word(&text) {
                    self.word_copy(ui.ctx(), &word, Some(&word));
                }
            } else if let Some(url) = define::url(&text) {
                if let Err(e) = define::open(&url) {
                    self.message = Some((format!("Cannot open the browser: {e}"), Instant::now()));
                }
            }
        }
        // Ctrl+C: the clipboard gets the selection without the note marks. `define` took the copy out of the output.
        if let Some(text) = define::copied(ui.ctx()) {
            let text = self.clean_selection(&text);
            ui.ctx().copy_text(text);
        }
        // Search: opens the panel. Next hit / previous hit while the panel is open.
        if !self.on_shelf() && k_search {
            self.search.open_panel_if(self.book.is_some());
            if self.search.open {
                self.display.open = false;
                self.readbox.open = false;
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
                self.voice.give_way();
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
        } else if key_esc && self.readbox.open {
            self.readbox.open = false;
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
        // Not known while only part of the book is in.
        let percent = self.book.as_ref().filter(|b| !b.partial).map(|b| (self.top * 100 / b.blocks.len().saturating_sub(1).max(1)).min(100));
        let left = self.book.as_ref().and_then(|b| self.count.minutes(self.opened, b, self.top));
        let state = bar::State { title, percent, left, contents_open: self.sidebar.open && !self.sidebar.peek && !self.sidebar.popping(), recents_open: self.show_recents, search_open: self.search.open, display_open: self.display.open, reading: self.voice.busy(), paused: self.voice.paused(), read_open: self.readbox.open, pron_open: self.pronbox.open, settings_open: self.prefs.open, theme: look::theme(), has_recents: !self.recents.list.is_empty(), flash };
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
            self.galleys.clear();
            self.restore = Some(self.top);
            self.glide.stop();
        }
        if changed.colors {
            theme::apply(ui.ctx());
        }
        // The read aloud dialog.
        if !shelf {
            match self.readbox.show(ui.ctx(), top_bar.bottom, &colors, &mut self.voice) {
                Some(readbox::Request::Folder) => self.choose_voice_folder(),
                Some(readbox::Request::DefaultFolder) => self.set_voice_folder(None),
                None => {}
            }
        }
        // The pronunciation list: only its cross closes it.
        if let Some(icons) = self.icons.as_ref().filter(|_| !shelf) {
            let changed = self.pronbox.show(ui.ctx(), top_bar.bottom, self.db.as_ref(), self.path.as_deref(), icons, &colors);
            self.pron_changed(changed);
            if self.pronbox.take_copy() {
                self.scan_words(ui.ctx());
            }
            if self.pronbox.take_prompt() {
                self.copy_prompt(ui.ctx());
            }
            if let Some(word) = self.pronbox.take_row_copy() {
                self.word_copy(ui.ctx(), &word, Some(&word));
            }
            let words = self.pronbox.uses.take_wanted();
            if !words.is_empty() {
                self.count_words(ui.ctx(), words);
            }
            if let Some(block) = self.pronbox.uses.take_jump() {
                if self.book.as_ref().is_some_and(|b| block < b.blocks.len()) {
                    self.go(ui.ctx(), block);
                }
            }
            match self.pronbox.take_play() {
                Some(Some((word, block))) => self.say(ui.ctx(), &word, block),
                Some(None) => self.preview.stop(),
                None => {}
            }
        }
        self.tend_preview(shelf);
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
        // A press outside the read aloud dialog closes it; its own button toggles it. As above for an open list.
        if self.readbox.open && !egui::Popup::is_any_open(ui.ctx()) {
            let at = ui.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None });
            if at.is_some_and(|p| !self.readbox.contains(p) && !top_bar.voice.is_some_and(|r| r.contains(p))) {
                self.readbox.open = false;
            }
        }
        // A press outside the search closes it; its own button toggles it (html has none).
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
            let mut shown = false;
            if let Some((text, since)) = &self.message {
                let left = MESSAGE_TIME.saturating_sub(since.elapsed());
                if left.is_zero() {
                    self.message = None;
                } else {
                    ui.colored_label(ui.visuals().warn_fg_color, text);
                    ui.ctx().request_repaint_after(left);
                    shown = true;
                }
            }
            // Stays while the database is closed: nothing is saved then (R39).
            if !shown && self.db.is_none() {
                ui.colored_label(ui.visuals().warn_fg_color, "Nothing is saved: the database could not be opened.");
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
            if let Some(offset) = self.glide.step(ui.ctx(), top_bar.theme_hover || self.readbox.hovered(ui.ctx()) || self.pronbox.hovered(ui.ctx()) || self.note.holds_wheel(ui.ctx()) || self.sidebar.hovered(ui.ctx()) || self.search.hovered(ui.ctx()) || self.display.hovered(ui.ctx()) || self.prefs.hovered(ui.ctx()) || (self.show_recents && self.recents.hovered(ui.ctx()))).or(moved) {
                area = area.vertical_scroll_offset(offset);
            }
            // Read aloud: the sentence to find on screen, and a frame that moves the view for a restore is left alone.
            let read = self.reading.as_ref().map(|f| (f.block, f.from..f.to)).or_else(|| self.read_at.clone());
            // The word being said, or its sentence when the model gave no word times; none when the highlight is off or while
            // the sound is being made.
            let lit = if voice::highlight() == 3 { None } else { self.voice.word().or_else(|| self.read_at.clone().filter(|_| self.voice.wordless())) };
            let (mut spot, mut restoring) = (None, false);
            let out = area.show(ui, |ui| {
                // Page zoom: the column grows and shrinks with the text, never wider than the window.
                let body = self.size.round();
                let width = (look::column() * body / BODY_SIZE).min(ui.available_width());
                if (width - self.width).abs() > 0.5 {
                    self.width = width;
                    self.heights.fill(0.0);
                    self.galleys.clear();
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
                // Kept for the settle frames of this restore, then dropped.
                let hold = self.hold;
                if self.settle.is_none() {
                    self.hold = None;
                }
                let margin = (ui.available_width() - width) / 2.0;
                ui.horizontal_top(|ui| {
                    ui.add_space(margin);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        self.glide.column(ui.cursor().left(), width);
                        ui.spacing_mut().item_spacing.y = body * look::paragraph();
                        restoring = restore.is_some();
                        let (first, into, found) = view::show_blocks(ui, book, &mut self.heights, &mut self.galleys, &mut self.textures, body, restore, hold, mark, read, lit, &mut hits);
                        spot = found;
                        // In a restore frame the view has not moved yet: keep the old value.
                        if restore.is_none() {
                            self.top = first;
                            self.into = into;
                        }
                    });
                });
            });
            self.glide.follow(out.state.clamped_offset().y, out.content_size.y, out.inner_rect);
            if !restoring && self.settle.is_none() {
                voice::place(&mut self.reading, &mut self.read_seen, spot, out.inner_rect, out.state.clamped_offset().y, self.top, &mut self.glide);
            }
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
        // Right-click menu on selected text (`copymenu.rs`). The press was taken out of the input, the text comes one frame later.
        if let Some((at, text)) = define::menu(ui.ctx()) {
            let text = self.clean_selection(&text);
            if !shelf && !text.trim().is_empty() {
                self.copy_menu.open(at, text);
            }
        }
        if let Some((pick, text)) = self.copy_menu.show(ui.ctx(), &colors) {
            match pick {
                copymenu::Pick::Copy => ui.ctx().copy_text(text),
                copymenu::Pick::Llm => self.word_copy(ui.ctx(), &text, None),
                copymenu::Pick::Prompt => self.copy_prompt(ui.ctx()),
                copymenu::Pick::Define => {
                    if let Some(url) = define::url(&text) {
                        if let Err(e) = define::open(&url) {
                            self.message = Some((format!("Cannot open the browser: {e}"), Instant::now()));
                        }
                    }
                }
            }
        }
        self.word_copied(ui.ctx());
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
        // The wheel over the theme button: up = the one before, down = the next.
        if top_bar.theme_wheel != 0 {
            let n = look::THEMES.len() as i32;
            look::set_theme((look::theme() as i32 + top_bar.theme_wheel).rem_euclid(n) as usize);
            theme::apply(ui.ctx());
        }
        // Another book: the reading ends.
        if self.voice.busy() && self.voice.book != self.path {
            self.voice.stop();
        }
        if !self.voice.busy() {
            self.reading = None;
            self.read_at = None;
        }
        if let Some(reading) = self.voice.announce() {
            if !self.on_shelf() {
                // First sentence, or one after Previous / Next: always. Else only while the last one is still on screen.
                let follow = reading.first || self.read_seen;
                self.read_at = Some((reading.block, reading.from..reading.to));
                self.reading = follow.then_some(reading);
                ui.ctx().request_repaint();
            }
        }
        let far = self.reading.as_mut().filter(|f| f.far && !f.jumped).map(|f| {
            f.jumped = true;
            f.block
        });
        if let Some(block) = far {
            self.jump(ui.ctx(), block);
        }
        if let Some(e) = self.voice.poll() {
            self.message = Some((e, Instant::now()));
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
            // As the display button: it closes the search first.
            Some(bar::Press::Voice) => {
                self.search.close();
                self.readbox.open = !self.readbox.open;
            }
            Some(bar::Press::Pronunciation) => self.pronbox.open_panel(&self.voice.folder()),
            Some(bar::Press::Play) => {
                let ctx = ui.ctx().clone();
                self.toggle_reading(&ctx);
            }
            Some(bar::Press::Stop) => self.voice.stop(),
            Some(bar::Press::Back) => self.voice.skip(-1),
            Some(bar::Press::Forward) => self.voice.skip(1),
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
        if let Some((block, byte)) = hits.word {
            let (ctx, alt) = (ui.ctx().clone(), ui.input(|i| i.modifiers.alt));
            self.read_from(&ctx, block, byte, alt);
        }
        if let Some(link) = hits.click {
            let ctx = ui.ctx().clone();
            self.follow(&ctx, link);
        }
    }
}
