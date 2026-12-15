//! The read aloud dialog (html `#vp`: markup 381-395, CSS 83-129, 168-175, 198, 238-245): voice, voice folder, speed, volume.
//! Top right under the bar. It closes as the other panels do: a press outside, Esc, its own button or the search
//! (the html keeps it open until its cross). Rows as the html `7h` rule makes them: 10 px above and below, a
//! `--sep` line between. The pronunciation list has a bar button and a panel of its own (`pronbox.rs`).

use std::time::Instant;

use eframe::egui::{self, Color32, Stroke};

use crate::blank;
use crate::display::{self, BORDER, NAME_GAP, RADIUS, TEXT};
use crate::theme::{self, Colors, ZOOM};
use crate::voice::{self, Voice};
use crate::{library, widgets, App};

/// Width (html 320) and padding (html 14), zoomed; the gap under the bar (html `--bh` + 9 px) and to the window bottom.
const WIDTH: f32 = 320.0 * ZOOM;
const PAD: f32 = 14.0 * ZOOM;
const TOP: f32 = 9.0 * ZOOM;
const BOTTOM: f32 = 10.0;

/// What the dialog asks the app to do.
pub enum Request {
    /// Ask for the voice folder.
    Folder,
    /// Back to the default voice folder.
    DefaultFolder,
}

#[derive(Default)]
pub struct ReadBox {
    pub open: bool,
    /// Where the dialog was last drawn.
    rect: Option<egui::Rect>,
    /// The voice folder and the files it lacks, looked up when the dialog opens or the folder changes (R34).
    files: Option<(std::path::PathBuf, Vec<&'static str>)>,
}

impl ReadBox {
    /// The pointer is on the dialog: the wheel is its, not the book's.
    pub fn hovered(&self, ctx: &egui::Context) -> bool {
        self.rect.is_some_and(|r| ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| r.contains(p))))
    }

    /// The point is on the dialog.
    pub fn contains(&self, at: egui::Pos2) -> bool {
        self.rect.is_some_and(|r| r.contains(at))
    }

    /// Shows the dialog from `from` (lower edge of the bar) downwards.
    pub fn show(&mut self, ctx: &egui::Context, from: f32, colors: &Colors, voice: &mut Voice) -> Option<Request> {
        if !self.open {
            self.rect = None;
            self.files = None;
            return None;
        }
        let screen = ctx.content_rect();
        let width = WIDTH.min(screen.width() - 20.0).max(100.0);
        let at = egui::pos2((screen.right() - width - 10.0 * ZOOM).max(screen.left() + 4.0), from + TOP);
        let pad = PAD.round();
        let frame = egui::Frame::new()
            .fill(colors.ui)
            .stroke(Stroke::new(BORDER, colors.border))
            .corner_radius(10.0 * ZOOM)
            .inner_margin(egui::Margin::same(pad as i8))
            .shadow(egui::Shadow { offset: [0, 10], blur: 29, spread: 0, color: Color32::from_black_alpha(119) });
        let room = (screen.bottom() - BOTTOM - at.y - 2.0 * (pad + BORDER)).max(80.0);
        let inner = width - 2.0 * (pad + BORDER);
        let mut request = None;
        let (mut pick, mut speed, mut volume, mut highlight) = (voice.pick, voice::speed(), voice::volume(), voice::highlight());
        let folder = voice.folder();
        if self.files.as_ref().is_none_or(|(f, _)| *f != folder) {
            let lacks = voice::FILES.into_iter().filter(|name| !folder.join(name).is_file()).collect();
            self.files = Some((folder.clone(), lacks));
        }
        let missing: Vec<&str> = self.files.as_ref().map(|(_, lacks)| lacks.clone()).unwrap_or_default();
        let area = egui::Area::new(egui::Id::unique("read aloud dialog")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(inner);
                ui.set_max_height(room);
                ui.style_mut().override_font_id = Some(widgets::font(TEXT));
                ui.spacing_mut().button_padding = egui::vec2(8.0 * ZOOM, 5.0 * ZOOM);
                // Boxes and buttons take the book background, sliders the accent colour (html `--bg`, `accent-color`).
                let radius: egui::CornerRadius = RADIUS.into();
                let visuals = ui.visuals_mut();
                visuals.selection.bg_fill = theme::ACCENT;
                for state in [&mut visuals.widgets.inactive, &mut visuals.widgets.hovered, &mut visuals.widgets.active, &mut visuals.widgets.open] {
                    state.weak_bg_fill = colors.bg;
                    state.corner_radius = radius;
                }
                egui::ScrollArea::vertical().id_salt("read aloud list").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0 * ZOOM, 0.0);
                    let wide = ui.available_width();
                    // Title (html `#vh`: h4 13 px, 85 %).
                    library::put(ui, "Read aloud", widgets::bold(13.0 * ZOOM), wide, 1, colors.fg.gamma_multiply(0.85));
                    display::split(ui, colors, true);
                    // Voice.
                    ui.label(egui::RichText::new("Voice").font(widgets::bold(TEXT)));
                    ui.add_space(NAME_GAP);
                    egui::ComboBox::from_id_salt("read aloud voice")
                        .selected_text(voice::VOICES[pick.min(voice::VOICES.len() - 1)].name)
                        .width(ui.available_width() - 8.0)
                        .popup_style(egui::style::StyleModifier::new(display::list_style(colors)))
                        .show_ui(ui, |ui| {
                            for (i, choice) in voice::VOICES.iter().enumerate() {
                                ui.selectable_value(&mut pick, i, choice.name);
                            }
                        });
                    display::split(ui, colors, true);
                    // Where the voice files are, and whether they are all there (html `#tvn`, `#tfr`).
                    let small = widgets::font(12.0 * ZOOM);
                    let muted = colors.fg.gamma_multiply(0.7);
                    library::put(ui, &folder.to_string_lossy(), small.clone(), wide, 3, colors.fg.gamma_multiply(0.9));
                    ui.add_space(4.0 * ZOOM);
                    let status = if missing.is_empty() { "All voice files found.".to_owned() } else { format!("Not in this folder: {}.", missing.join(", ")) };
                    library::put(ui, &status, small.clone(), wide, 4, if missing.is_empty() { muted } else { theme::RED });
                    ui.add_space(6.0 * ZOOM);
                    let pad = egui::vec2(10.0, 5.0) * ZOOM;
                    if widgets::button(ui, "Choose voice folder\u{2026}", widgets::font(TEXT), pad, RADIUS, Some(wide), colors.bg, colors.border, colors.fg).clicked() {
                        request = Some(Request::Folder);
                    }
                    if voice.chosen.is_some() {
                        ui.add_space(4.0 * ZOOM);
                        if widgets::button(ui, "Use the default folder", widgets::font(TEXT), pad, RADIUS, Some(wide), colors.bg, colors.border, colors.fg).clicked() {
                            request = Some(Request::DefaultFolder);
                        }
                    }
                    ui.add_space(4.0 * ZOOM);
                    library::put(ui, "A different onnxruntime.dll is used after a restart.", widgets::font(11.0 * ZOOM), wide, 2, muted);
                    display::split(ui, colors, true);
                    // Speed and volume.
                    display::row(ui, colors, "Speed", &mut speed, voice::SPEED, 0.05, " \u{d7}");
                    display::split(ui, colors, true);
                    display::row(ui, colors, "Volume", &mut volume, voice::VOLUME, 5.0, " %");
                    display::split(ui, colors, true);
                    // How the word being read is marked (html `#hls`).
                    ui.label(egui::RichText::new("Highlight").font(widgets::bold(TEXT)));
                    ui.add_space(NAME_GAP);
                    let marks = egui::ComboBox::from_id_salt("read aloud highlight")
                        .selected_text(voice::HIGHLIGHTS[highlight.min(voice::HIGHLIGHTS.len() - 1)])
                        .width(ui.available_width() - 8.0)
                        .popup_style(egui::style::StyleModifier::new(display::list_style(colors)))
                        .show_ui(ui, |ui| {
                            for (i, name) in voice::HIGHLIGHTS.iter().enumerate() {
                                ui.selectable_value(&mut highlight, i, *name);
                            }
                        });
                    let n = display::alt_wheel_list(ui, marks.response.rect);
                    highlight = (highlight as i32 - n).clamp(0, voice::HIGHLIGHTS.len() as i32 - 1) as usize;
                });
            });
        });
        self.rect = Some(area.response.rect);
        voice.pick = pick;
        voice::set_speed(speed);
        voice::set_volume(volume);
        voice::set_highlight(highlight);
        request
    }
}

impl App {
    /// Writes what was typed in the pronunciation list panel.
    pub fn save_pron(&mut self) {
        if let Err(e) = self.pronbox.save(self.db.as_ref()) {
            self.message = Some((e, Instant::now()));
        }
    }

    /// Selected text without the note marks of the book (`blank::selection`): for the add key, Copy, Define and `LLM copy`.
    pub fn clean_selection(&self, text: &str) -> String {
        self.book.as_ref().map_or_else(|| text.to_owned(), |book| crate::blank::selection(book, text))
    }

    /// The add key: the selected word goes into a new row of the pronunciation list. Gives the word (the app copies its row).
    pub fn add_word(&mut self, selection: &str) -> Option<String> {
        match crate::pron::picked(selection) {
            Some(word) => {
                self.pronbox.add_word(&self.voice.folder(), word.clone());
                self.pronbox.asking(&word);
                Some(word)
            }
            None => {
                self.message = Some(("Select one to six words first.".to_owned(), Instant::now()));
                None
            }
        }
    }

    /// The text of every block as the voice reads it, made once per opened book (R35: the pass over the whole book is not made
    /// again at each start of the reading, each `LLM copy` or count). None while there is no book or it is still loading.
    pub fn spoken_texts(&mut self) -> Option<std::sync::Arc<Vec<String>>> {
        let book = self.book.as_ref().filter(|b| !b.partial)?;
        if let Some((opened, texts)) = &self.spoken {
            if *opened == self.opened {
                return Some(texts.clone());
            }
        }
        let texts = std::sync::Arc::new(book.blocks.iter().map(|b| blank::spoken(book, b)).collect::<Vec<_>>());
        self.spoken = Some((self.opened, texts.clone()));
        Some(texts)
    }

    /// Counts `words` of the pronunciation list in the book, on a thread; the panel takes the result. Not while only a part of
    /// the book is loaded: the block numbers would be those of the part.
    pub fn count_words(&mut self, ctx: &egui::Context, words: Vec<String>) {
        let Some(texts) = self.spoken_texts() else { return };
        let (send, receive) = std::sync::mpsc::channel();
        let (ctx, asked) = (ctx.clone(), words.clone());
        std::thread::spawn(move || {
            let _ = send.send(crate::pron::uses(&texts, &asked));
            ctx.request_repaint();
        });
        self.pronbox.uses.counting(words, receive);
    }

    /// The play button of a rule: the reading pauses, and the word is read in the first sentence of the book that has it
    /// (`block`), with the rules as they are on screen.
    pub fn say(&mut self, ctx: &egui::Context, word: &str, block: Option<usize>) {
        self.voice.give_way();
        self.load_pron();
        let found = self.book.as_ref().and_then(|book| block.and_then(|n| book.blocks.get(n)).map(|b| crate::blank::spoken(book, b)));
        let word = word.trim();
        let text = crate::pron::sample(found.as_deref().unwrap_or_default(), word);
        // Only the word is said: the sentence stops after it and the sound starts at it. The words before it are the
        // context the model needs (a word alone is flat), and the click start cuts their sound away. Text after it would not help.
        let (text, from) = match crate::pron::place(&text, word) {
            Some((from, to)) => {
                let more = text[to..].chars().any(char::is_alphanumeric);
                (if more { format!("{}.", &text[..to]) } else { text }, Some(from))
            }
            None => (text, None),
        };
        self.preview.chosen = self.voice.chosen.clone();
        self.preview.pick = self.voice.pick;
        self.preview.book = self.path.clone();
        self.preview.start(ctx, std::sync::Arc::new(vec![text]), 0, from);
    }

    /// Once a frame: the sample ends with its sentence, its panel or its book.
    pub fn tend_preview(&mut self, shelf: bool) {
        if let Some(e) = self.preview.poll() {
            self.message = Some((e, Instant::now()));
        }
        if self.preview.busy() && (shelf || !self.pronbox.open || self.preview.book != self.path || self.preview.ended()) {
            self.preview.stop();
        }
        if !self.preview.busy() {
            self.pronbox.played();
        }
    }

    /// The panel changed the stored list: the voice takes the new rules for what it makes from now on.
    pub fn pron_changed(&mut self, changed: Result<bool, String>) {
        match changed {
            Ok(true) => self.load_pron(),
            Ok(false) => {}
            Err(e) => self.message = Some((e, Instant::now())),
        }
    }

    /// The pronunciation rules of the global list and of this book go to the voice (`pron.rs`).
    fn load_pron(&mut self) {
        self.save_pron();
        crate::pron::set(crate::pron::load(self.db.as_ref(), self.path.as_deref()));
    }

    /// The play button and its key: pause or go on while the voice reads, else read from the top block on screen.
    pub fn toggle_reading(&mut self, ctx: &egui::Context) {
        self.preview.stop();
        if self.voice.busy() {
            self.voice.toggle_pause();
        } else if self.book.is_some() {
            match self.spoken_texts() {
                None => self.message = Some(("Still loading the book.".to_owned(), Instant::now())),
                Some(texts) => {
                    self.voice.book = self.path.clone();
                    self.load_pron();
                    self.voice.start(ctx, texts, self.top, None);
                }
            }
        }
    }

    /// A click on a word (html `ttsClick`): while the voice reads or is paused it goes on from there. With Alt it starts there.
    pub fn read_from(&mut self, ctx: &egui::Context, block: usize, byte: usize, alt: bool) {
        self.preview.stop();
        if self.voice.busy() {
            self.voice.seek(block, byte);
        } else if alt && self.book.is_some() {
            match self.spoken_texts() {
                None => self.message = Some(("Still loading the book.".to_owned(), Instant::now())),
                Some(texts) => {
                    self.voice.book = self.path.clone();
                    self.load_pron();
                    self.voice.start(ctx, texts, block, Some(byte));
                }
            }
        }
    }
}
