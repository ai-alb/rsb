//! Over 500 lines on purpose: the panel's state and its drawing stay together.
//! The pronunciation list panel (`design.md` D3, row layout A): opened from its button in the bar, closed by its cross only.
//! Not in the html, which has one text box in the read aloud dialog; the panel looks like its search panel (CSS 148-160), the
//! tabs like the contents tabs (50-53). One row per rule, `word | spoken as | x`, for this book or for all books. A row with a
//! fault is marked and not saved. `LLM paste` adds the rules of an LLM answer (existing words win), `Undo last paste` takes
//! them out again. `LLM copy` puts the words to check on the clipboard (`pronscan.rs`). `Import…` adds the rules of a text
//! file (`pronfile.rs`), asking where a word has another rule there; `Export…` writes the list on show. Under each row: how
//! often the book has the word, a click goes to the first place. The add key puts the selected word in a new row (`add_word`).

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, TryRecvError};

use eframe::egui::{self, Color32, Stroke, StrokeKind};

use crate::db::Db;
use crate::g2p::{self, Json};
use crate::icons::Icons;
use crate::theme::{self, Colors, ZOOM};
use crate::pronscan::{self, Scan};
use crate::pronuse::{self, Uses};
use crate::{library, pron, pronfile, pronpaste, widgets};

/// Panel width (html 380) and padding (12), zoomed; the gap under the bar and to the window edges.
const WIDTH: f32 = 380.0 * ZOOM;
const PAD: f32 = 12.0 * ZOOM;
const TOP: f32 = 9.0 * ZOOM;
const EDGE: f32 = 10.0;
const GAP: f32 = 8.0 * ZOOM;
const RADIUS: f32 = 6.0 * ZOOM;
const TEXT: f32 = 14.0 * ZOOM;
const SMALL: f32 = 12.0 * ZOOM;
/// The close and play boxes (html `.bx`, 28 px).
const CLOSE: f32 = 28.0 * ZOOM;

#[derive(Default)]
struct Row {
    /// Stays with the row when others are removed: the text boxes keep their cursor.
    id: u64,
    word: String,
    said: String,
}

#[derive(Default)]
pub struct PronBox {
    pub open: bool,
    /// Where the panel was last drawn.
    rect: Option<egui::Rect>,
    /// The list for all books is shown, not the one of this book.
    all: bool,
    rows: Vec<Row>,
    /// The database key of the list in `rows`; None: not read yet.
    key: Option<String>,
    filter: String,
    /// `rows` differ from what is stored.
    dirty: bool,
    next: u64,
    /// The row whose box takes the keyboard: its word box, or with `true` its "spoken as" box.
    focus: Option<(u64, bool)>,
    /// The row whose sample plays.
    playing: Option<u64>,
    /// A play button was pressed: the word and the first block that has it, or None to stop. The app has the voice.
    play: Option<Option<(String, Option<usize>)>>,
    /// The word from the book to put in a row (`add_word`), until the list is read.
    pending: Option<String>,
    /// How often the book has each word (the line under its row).
    pub uses: Uses,
    /// The phonemes the voice has; None: its `config.json` could not be read, so none is refused.
    known: Option<HashSet<char>>,
    /// `LLM paste` was pressed at this moment: the clipboard text arrives as a paste event a frame later.
    waiting: Option<std::time::Instant>,
    /// The rows that the last paste or import added: undo takes them out again.
    undo: Vec<u64>,
    /// The rows that the last import changed, with what they said before: undo puts it back.
    replaced: Vec<(u64, String)>,
    /// Rows that the imported file says otherwise, with what it says: waiting for `Keep mine` or `Use file`.
    differ: Vec<(u64, String)>,
    /// That import added nothing, so `Use file` starts a new undo.
    fresh: bool,
    /// The undo is that of an import, not of a paste.
    imported: bool,
    /// What the last paste, import, export or undo did, shown under the buttons.
    note: String,
    /// The word scan of `LLM copy` while it runs.
    scan: Option<Receiver<Result<Scan, String>>>,
    /// `LLM copy` was pressed: the app starts the scan, it has the book.
    copy_asked: bool,
}

/// The phonemes of the voice in `folder`.
fn phonemes(folder: &std::path::Path) -> Option<HashSet<char>> {
    let text = std::fs::read_to_string(folder.join("config.json")).ok()?;
    let Json::Obj(mut config) = g2p::read(&text) else { return None };
    let Json::Obj(vocab) = config.remove("vocab")? else { return None };
    Some(vocab.keys().filter_map(|k| k.chars().next()).collect())
}

/// Why a row with both sides filled cannot be saved.
fn fault(word: &str, said: &str, known: Option<&HashSet<char>>) -> Option<String> {
    if word.contains('=') || word.starts_with('#') {
        return Some("A word cannot hold = or start with #.".to_owned());
    }
    if !said.starts_with('/') {
        return None;
    }
    let Some(inner) = said.strip_prefix('/').and_then(|s| s.strip_suffix('/')).map(str::trim).filter(|s| !s.is_empty()) else {
        return Some("Phonemes go between two slashes.".to_owned());
    };
    let known = known?;
    inner.chars().find(|c| *c != ' ' && !known.contains(c)).map(|c| format!("The voice has no sound \u{201C}{c}\u{201D}."))
}

/// The fault of each row. A word that an earlier row has is one too.
fn faults(rows: &[Row], known: Option<&HashSet<char>>) -> Vec<Option<String>> {
    let mut seen = HashSet::new();
    rows.iter()
        .map(|row| {
            let word = row.word.split_whitespace().collect::<Vec<_>>().join(" ");
            let said = row.said.trim();
            if word.is_empty() || said.is_empty() {
                return None;
            }
            let found = fault(&word, said, known);
            if found.is_none() && !seen.insert(word.to_lowercase()) {
                return Some("This word is already in the list.".to_owned());
            }
            found
        })
        .collect()
}

impl PronBox {
    /// The pointer is on the panel: the wheel is its, not the book's.
    pub fn hovered(&self, ctx: &egui::Context) -> bool {
        self.open && self.rect.is_some_and(|r| ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| r.contains(p))))
    }

    /// Opens the panel. `folder`: the voice folder. The list is read again. A panel that is open already is left as it is.
    pub fn open_panel(&mut self, folder: &std::path::Path) {
        if self.open {
            return;
        }
        self.open = true;
        self.known = phonemes(folder);
        if !self.dirty {
            self.key = None;
        }
    }

    /// Opens the panel with `word` (from the book) in a row, the keyboard in its "spoken as" box.
    pub fn add_word(&mut self, folder: &std::path::Path, word: String) {
        self.open_panel(folder);
        self.pending = Some(word);
    }

    /// The row of `word`: the one that has it, else a new one.
    fn place_word(&mut self, word: String) {
        let key = pronscan::name(&word);
        let had = self.rows.iter().find(|r| pronscan::name(&r.word) == key).map(|r| r.id);
        let id = had.unwrap_or_else(|| {
            self.next += 1;
            self.rows.push(Row { id: self.next, word, said: String::new() });
            self.next
        });
        self.filter.clear();
        self.focus = Some((id, true));
    }

    /// A pressed play button, once.
    pub fn take_play(&mut self) -> Option<Option<(String, Option<usize>)>> {
        self.play.take()
    }

    /// No sample plays (any more).
    pub fn played(&mut self) {
        self.playing = None;
    }

    /// `LLM copy` was pressed since the last call.
    pub fn take_copy(&mut self) -> bool {
        std::mem::take(&mut self.copy_asked)
    }

    /// The word scan has started.
    pub fn scanning(&mut self, job: Receiver<Result<Scan, String>>) {
        self.scan = Some(job);
        self.note = "Looking over the words of the book\u{2026}".to_owned();
    }

    /// The word scan has ended: the prompt goes on the clipboard, its words are kept for the answer.
    fn scanned(&mut self, ctx: &egui::Context, db: Option<&Db>) -> Result<(), String> {
        let Some(job) = &self.scan else { return Ok(()) };
        let found = match job.try_recv() {
            Err(TryRecvError::Empty) => return Ok(()),
            Err(TryRecvError::Disconnected) => Err("the scan stopped".to_owned()),
            Ok(found) => found,
        };
        self.scan = None;
        self.note = match found {
            Err(e) => format!("Cannot look over the words: {e}"),
            Ok(found) if found.words.is_empty() => "No words left to check in this book.".to_owned(),
            Ok(found) => {
                if let Some(db) = db {
                    pronscan::keep_batch(db, &found.words)?;
                }
                ctx.copy_text(found.prompt);
                format!("Copied {} of {} words to check. Paste into an LLM, copy its answer, press LLM paste.", found.words.len(), found.total)
            }
        };
        Ok(())
    }

    /// Writes the list if it changed: the rows with both sides filled and no fault. True when it was written.
    pub fn save(&mut self, db: Option<&Db>) -> Result<bool, String> {
        let (true, Some(db), Some(key)) = (self.dirty, db, self.key.as_deref()) else { return Ok(false) };
        let text = self.lines();
        db.set_setting(key, &text).map_err(|e| format!("Cannot save the pronunciation list: {e}"))?;
        self.dirty = false;
        Ok(true)
    }

    /// The list as text, one rule per line: the rows with both sides filled and no fault.
    fn lines(&self) -> String {
        let faults = faults(&self.rows, self.known.as_ref());
        let mut text = String::new();
        for (row, fault) in self.rows.iter().zip(faults) {
            let word = row.word.split_whitespace().collect::<Vec<_>>().join(" ");
            let said = row.said.trim();
            if fault.is_none() && !word.is_empty() && !said.is_empty() {
                text.push_str(&format!("{word} = {said}\n"));
            }
        }
        text
    }

    /// Reads the list of `key` into the rows.
    fn load(&mut self, db: Option<&Db>, key: String) -> Result<(), String> {
        self.rows.clear();
        self.filter.clear();
        self.dirty = false;
        self.focus = None;
        self.undo.clear();
        self.replaced.clear();
        self.differ.clear();
        self.note.clear();
        let Some(db) = db else { return Ok(()) };
        // Not read: the key stays unset, so that nothing is written over the stored list.
        let text = db.setting(&key).map_err(|e| format!("Cannot read the pronunciation list: {e}"))?.unwrap_or_default();
        for (word, said) in pron::parse(&text) {
            self.next += 1;
            self.rows.push(Row { id: self.next, word, said });
        }
        self.key = Some(key);
        Ok(())
    }

    /// Adds the rules of an LLM answer to the list on show: one line per word, a word that is there already keeps its rule (yours
    /// wins), a line with a fault (no such sound) is refused. The rows added can be taken out again (`undo_last`). A whole
    /// answer (with `END`) also marks the other words of the last copy as checked.
    fn paste(&mut self, text: &str, db: Option<&Db>) -> Result<(), String> {
        if text.trim_start().starts_with(pronscan::HEADER) {
            self.note = "That is the prompt. Copy the answer of the LLM, then press LLM paste.".to_owned();
            return Ok(());
        }
        let lines = pronpaste::answer_lines(text);
        let ended = pronpaste::ended(text);
        if lines.is_empty() && !ended {
            self.note = "Nothing to add: the text has no lines like word = spoken as.".to_owned();
            return Ok(());
        }
        // A paste ends the question of an import: its undo must not mix with that of the paste.
        self.differ.clear();
        let answered: HashSet<String> = lines.iter().map(|(word, _)| pronscan::name(word)).collect();
        let mut have: HashSet<String> = self.rows.iter().map(|r| pronscan::name(&r.word)).collect();
        let (mut added, mut there, mut refused, mut unsure) = (Vec::new(), 0usize, 0usize, 0usize);
        let mut first: Option<String> = None;
        for (word, said) in lines {
            if pronpaste::unsure(&said) {
                unsure += 1;
                continue;
            }
            let key = pronscan::name(&word);
            if have.contains(&key) {
                there += 1;
                continue;
            }
            if let Some(why) = fault(&word, &said, self.known.as_ref()) {
                refused += 1;
                if first.is_none() {
                    first = Some(format!("{word} ({why})"));
                }
                continue;
            }
            have.insert(key);
            added.push((word, said));
        }
        let count = added.len();
        if count > 0 {
            self.undo.clear();
            self.replaced.clear();
            self.imported = false;
            for (word, said) in added {
                self.next += 1;
                self.undo.push(self.next);
                self.rows.push(Row { id: self.next, word, said });
            }
            self.dirty = true;
            self.filter.clear();
        }
        let mut note = format!("Added {count} {}", if count == 1 { "rule" } else { "rules" });
        if there > 0 {
            note.push_str(&format!(", {there} already there"));
        }
        if refused > 0 {
            note.push_str(&format!(", refused {refused}"));
        }
        if unsure > 0 {
            note.push_str(&format!(", {unsure} unsure (asked again later)"));
        }
        note.push('.');
        if let Some(first) = first {
            note.push_str(&format!(" First refused: {first}"));
        }
        if let Some(db) = db.filter(|_| ended) {
            let right = pronscan::mark_checked(db, &answered)?;
            if right > 0 {
                note.push_str(&format!(" {right} other copied words marked as checked."));
            }
        }
        self.note = note;
        Ok(())
    }

    /// Adds the rules of an imported file to the list on show. A new word is added, a row without "spoken as" is filled, the
    /// same rule is left, a line with a fault is refused. A word with another rule here waits for `Keep mine` / `Use file`.
    fn import(&mut self, text: &str) {
        let rules = pron::parse(text);
        if rules.is_empty() {
            self.note = "Nothing to add: the file has no lines like word = spoken as.".to_owned();
            return;
        }
        let mut have: HashMap<String, (u64, String)> = HashMap::new();
        for row in &self.rows {
            have.entry(pronscan::name(&row.word)).or_insert_with(|| (row.id, row.said.trim().to_owned()));
        }
        let mut seen = HashSet::new();
        let (mut add, mut fill, mut differ) = (Vec::new(), Vec::new(), Vec::new());
        let (mut there, mut refused) = (0usize, 0usize);
        // The first refused line and the first word that differs, for the note.
        let (mut first, mut example): (Option<String>, Option<String>) = (None, None);
        for (word, said) in rules {
            let key = pronscan::name(&word);
            // The file has the word twice: its first line counts.
            if !seen.insert(key.clone()) {
                continue;
            }
            let mine = have.get(&key);
            if mine.is_some_and(|(_, now)| *now == said) {
                there += 1;
                continue;
            }
            if let Some(why) = fault(&word, &said, self.known.as_ref()) {
                refused += 1;
                if first.is_none() {
                    first = Some(format!("{word} ({why})"));
                }
                continue;
            }
            match mine {
                None => add.push((word, said)),
                Some((id, now)) if now.is_empty() => fill.push((*id, said)),
                Some((id, now)) => {
                    if example.is_none() {
                        example = Some(format!("{word}: yours {now}, file {said}"));
                    }
                    differ.push((*id, said));
                }
            }
        }
        let count = add.len() + fill.len();
        if count > 0 {
            self.undo.clear();
            self.replaced.clear();
            self.imported = true;
            for (word, said) in add {
                self.next += 1;
                self.undo.push(self.next);
                self.rows.push(Row { id: self.next, word, said });
            }
            for (id, said) in fill {
                if let Some(row) = self.rows.iter_mut().find(|r| r.id == id) {
                    self.replaced.push((id, std::mem::replace(&mut row.said, said)));
                }
            }
            self.dirty = true;
            self.filter.clear();
        }
        let mut note = format!("Added {count} {}", if count == 1 { "rule" } else { "rules" });
        if there > 0 {
            note.push_str(&format!(", {there} already there"));
        }
        if refused > 0 {
            note.push_str(&format!(", refused {refused}"));
        }
        note.push('.');
        if let Some(example) = example {
            note.push_str(&format!(" {} with another rule here, first {example}.", differ.len()));
        } else if let Some(first) = first {
            note.push_str(&format!(" First refused: {first}"));
        }
        self.fresh = count == 0;
        self.differ = differ;
        self.note = note;
    }

    /// `Use file`: the rows that differ take what the imported file says.
    fn use_file(&mut self) {
        if std::mem::take(&mut self.fresh) {
            self.undo.clear();
            self.replaced.clear();
        }
        let mut count = 0usize;
        for (id, said) in std::mem::take(&mut self.differ) {
            if let Some(row) = self.rows.iter_mut().find(|r| r.id == id) {
                self.replaced.push((id, std::mem::replace(&mut row.said, said)));
                count += 1;
            }
        }
        self.imported = true;
        self.dirty |= count > 0;
        self.note = format!("Changed {count} {} to the file's.", if count == 1 { "rule" } else { "rules" });
    }

    /// `Export…`: the list on show goes to a file the user names. `book`: the book whose list it is.
    fn export(&mut self, book: Option<&str>) {
        let lines = self.lines();
        if lines.is_empty() {
            self.note = "No pronunciation rules to export.".to_owned();
            return;
        }
        let count = lines.lines().count();
        match pronfile::save(book, &lines) {
            None => {}
            Some(Ok(())) => self.note = format!("Exported {count} {}.", if count == 1 { "rule" } else { "rules" }),
            Some(Err(e)) => self.note = e,
        }
    }

    /// Takes out what the last paste or import added and puts back what it changed (rows still on the list).
    fn undo_last(&mut self) {
        let mut back = 0usize;
        for (id, said) in std::mem::take(&mut self.replaced) {
            if let Some(row) = self.rows.iter_mut().find(|r| r.id == id) {
                row.said = said;
                back += 1;
            }
        }
        let ids: HashSet<u64> = std::mem::take(&mut self.undo).into_iter().collect();
        let before = self.rows.len();
        self.rows.retain(|r| !ids.contains(&r.id));
        let gone = before - self.rows.len();
        self.differ.clear();
        self.dirty |= gone > 0 || back > 0;
        self.note = format!("Removed {gone} {}.", if gone == 1 { "rule" } else { "rules" });
        if back > 0 {
            self.note.push_str(&format!(" Put back {back}."));
        }
    }

    /// Shows the panel from `from` (lower edge of the bar) downwards, at the right edge. `book`: the path of the open book.
    /// True when the stored list changed.
    pub fn show(&mut self, ctx: &egui::Context, from: f32, db: Option<&Db>, book: Option<&str>, icons: &Icons, colors: &Colors) -> Result<bool, String> {
        // Also while the panel is shut: the copy was asked for.
        self.scanned(ctx, db)?;
        if !self.open {
            self.rect = None;
            return Ok(false);
        }
        let mut saved = false;
        let want = match book {
            Some(book) if !self.all => pron::book_key(book),
            _ => pron::GLOBAL.to_owned(),
        };
        if self.key.as_deref() != Some(want.as_str()) {
            saved |= self.save(db)?;
            self.key = None;
            self.load(db, want)?;
        }
        if self.key.is_some() {
            if let Some(word) = self.pending.take() {
                self.place_word(word);
            }
        }
        self.uses.update(book);
        // An LLM answer: from `LLM paste` (any time within 5 s), or Ctrl+V with the pointer on the panel and no box having the keyboard.
        let pasted = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Paste(t) = e { Some(t.clone()) } else { None }));
        if let Some(text) = pasted {
            let asked = self.waiting.take().is_some_and(|t| t.elapsed().as_secs() < 5);
            if (asked || (self.hovered(ctx) && ctx.memory(|m| m.focused().is_none()))) && self.key.is_some() {
                self.paste(&text, db)?;
            }
        }
        if self.waiting.is_some_and(|t| t.elapsed().as_secs() >= 5) {
            self.waiting = None;
        }
        let screen = ctx.content_rect();
        let width = WIDTH.min(screen.width() - 2.0 * EDGE).max(200.0);
        let at = egui::pos2(screen.right() - EDGE - width, from + TOP);
        let pad = PAD.round();
        let frame = egui::Frame::new()
            .fill(colors.ui)
            .stroke(Stroke::new(1.0, colors.border))
            .corner_radius(10.0 * ZOOM)
            .inner_margin(egui::Margin::same(pad as i8))
            .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(119) });
        let room = (screen.bottom() - EDGE - at.y - 2.0 * (pad + 1.0)).max(160.0);
        let inner = width - 2.0 * (pad + 1.0);
        let faults = faults(&self.rows, self.known.as_ref());
        let count = self.rows.iter().filter(|r| !r.word.trim().is_empty() && !r.said.trim().is_empty()).count();
        let (mut close, mut add, mut remove, mut typing, mut tab) = (false, false, None, false, self.all);
        let can_undo = !self.undo.is_empty() || !self.replaced.is_empty();
        let undo_label = if self.imported { "Undo last import" } else { "Undo last paste" };
        let (mut ask, mut undo_click, note) = (false, false, self.note.clone());
        let (mut pick, mut export, mut keep, mut theirs, asking) = (false, false, false, false, !self.differ.is_empty());
        let (mut copy, scanning) = (false, self.scan.is_some());
        // The row whose word is being typed (not counted yet), and a clicked count.
        let (mut editing, mut go) = (None, None);
        // A pressed play button: its row and word.
        let mut say = None;
        let area = egui::Area::new(egui::Id::unique("pronunciation panel")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(inner);
                ui.set_max_height(room);
                ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
                // Title and the close box.
                let (head, _) = ui.allocate_exact_size(egui::vec2(inner, CLOSE), egui::Sense::hover());
                let title = widgets::text(ui, "Pronunciation", widgets::bold(13.0 * ZOOM), inner - CLOSE, 1);
                ui.painter().galley(egui::pos2(head.left(), head.center().y - title.size().y / 2.0), title, colors.fg.gamma_multiply(0.85));
                let cross = egui::Rect::from_min_size(egui::pos2(head.right() - CLOSE, head.top()), egui::Vec2::splat(CLOSE));
                if widgets::close(ui, cross, egui::Id::unique("pronunciation close"), icons, colors.border, colors).clicked() {
                    close = true;
                }
                // Which list.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0 * ZOOM;
                    let half = (inner - 4.0 * ZOOM) / 2.0;
                    for (name, all) in [("This book", false), ("All books", true)] {
                        let chosen = self.all == all;
                        let (fill, edge) = if chosen { (colors.bg, colors.mark) } else { (Color32::TRANSPARENT, colors.border) };
                        let pad = egui::vec2(8.0 * ZOOM, 4.0 * ZOOM);
                        if widgets::button(ui, name, widgets::font(SMALL), pad, RADIUS, Some(half), fill, edge, colors.fg).clicked() {
                            tab = all;
                        }
                    }
                });
                typing |= field(ui, egui::Id::unique("pronunciation filter"), &mut self.filter, "Filter\u{2026}", inner, colors.fg, colors).has_focus();
                let line = format!("{count} {}", if count == 1 { "rule" } else { "rules" });
                library::put(ui, &line, widgets::font(SMALL), inner, 1, colors.fg.gamma_multiply(0.7));
                // The rows. The height left for them: the rows above and the buttons, note and hint below take about 336, and 36
                // more while an import asks.
                let below = if asking { 372.0 } else { 336.0 };
                let list = (room - below * ZOOM).max(80.0);
                let filter = self.filter.trim().to_lowercase();
                egui::ScrollArea::vertical().id_salt("pronunciation list").max_height(list).auto_shrink([false, true]).show(ui, |ui| {
                    // Room for the scroll bar is kept, so that the close box is never under it.
                    let box_width = ((inner - 2.0 * CLOSE - 3.0 * GAP - crate::scroll::BAR_WIDTH - 4.0) / 2.0).max(60.0);
                    for (i, row) in self.rows.iter_mut().enumerate() {
                        let new = self.focus.filter(|f| f.0 == row.id).map(|f| f.1);
                        let shown = filter.is_empty() || new.is_some() || row.word.to_lowercase().contains(&filter) || row.said.to_lowercase().contains(&filter);
                        if !shown {
                            continue;
                        }
                        let fault = faults.get(i).and_then(Option::as_ref);
                        ui.horizontal(|ui| {
                            let (at, _) = ui.allocate_exact_size(egui::Vec2::splat(CLOSE), egui::Sense::hover());
                            let id = egui::Id::unique(("pronunciation play", row.id));
                            if pronuse::play(ui, at, id, self.playing == Some(row.id), !row.word.trim().is_empty(), icons, colors) {
                                say = Some((row.id, row.word.clone()));
                            }
                            let word = field(ui, egui::Id::unique(("pronunciation word", row.id)), &mut row.word, "word", box_width, colors.fg, colors);
                            // A respelling is grey (the voice guesses its sound), phonemes are not; a fault is red.
                            let ink = if fault.is_some() {
                                theme::RED
                            } else if row.said.trim_start().starts_with('/') {
                                colors.icon
                            } else {
                                colors.fg.gamma_multiply(0.75)
                            };
                            let said = field(ui, egui::Id::unique(("pronunciation said", row.id)), &mut row.said, "spoken as", box_width, ink, colors);
                            if let Some(on_said) = new {
                                let target = if on_said { &said } else { &word };
                                target.request_focus();
                                target.scroll_to_me(None);
                                // A panel that has just opened is only measured in this frame: asked again in the next.
                                if !ui.is_sizing_pass() {
                                    self.focus = None;
                                }
                            }
                            if word.has_focus() {
                                editing = Some(row.id);
                            }
                            typing |= word.has_focus() || said.has_focus() || new.is_some();
                            self.dirty |= word.changed() || said.changed();
                            let (cross, _) = ui.allocate_exact_size(egui::Vec2::splat(CLOSE), egui::Sense::hover());
                            if widgets::close(ui, cross, egui::Id::unique(("pronunciation remove", row.id)), icons, colors.border, colors).clicked() {
                                remove = Some(row.id);
                            }
                        });
                        if let Some(fault) = fault {
                            library::put(ui, fault, widgets::font(11.0 * ZOOM), inner, 2, theme::RED);
                        }
                        if let Some((times, block)) = self.uses.get(&row.word) {
                            if pronuse::line(ui, times, inner, colors) {
                                go = Some(block);
                            }
                        }
                    }
                });
                let pad = egui::vec2(10.0 * ZOOM, 5.0 * ZOOM);
                if widgets::button(ui, "Add a word", widgets::font(TEXT), pad, RADIUS, Some(inner), colors.bg, colors.border, colors.fg).clicked() {
                    add = true;
                }
                // The LLM buttons (layout A, user 2026-12-15): copy the words to check, paste the answer, take the last one out.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    // The third button has the longest name.
                    let room = inner - 2.0 * GAP;
                    let (short, long) = (room * 0.3, room * 0.4);
                    let pad = egui::vec2(6.0 * ZOOM, 5.0 * ZOOM);
                    if scanning {
                        faded(ui, "Working\u{2026}", widgets::font(TEXT), pad, short, colors);
                    } else if widgets::button(ui, "LLM copy", widgets::font(TEXT), pad, RADIUS, Some(short), colors.bg, colors.border, colors.fg).clicked() {
                        copy = true;
                    }
                    if widgets::button(ui, "LLM paste", widgets::font(TEXT), pad, RADIUS, Some(short), colors.bg, colors.border, colors.fg).clicked() {
                        ask = true;
                    }
                    if can_undo {
                        if widgets::button(ui, undo_label, widgets::font(TEXT), pad, RADIUS, Some(long), colors.bg, colors.border, colors.fg).clicked() {
                            undo_click = true;
                        }
                    } else {
                        faded(ui, undo_label, widgets::font(TEXT), pad, long, colors);
                    }
                });
                // The file buttons, on a row of their own (user 2026-12-15).
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    let half = (inner - GAP) / 2.0;
                    let pad = egui::vec2(6.0 * ZOOM, 5.0 * ZOOM);
                    if widgets::button(ui, "Import\u{2026}", widgets::font(TEXT), pad, RADIUS, Some(half), colors.bg, colors.border, colors.fg).clicked() {
                        pick = true;
                    }
                    if widgets::button(ui, "Export\u{2026}", widgets::font(TEXT), pad, RADIUS, Some(half), colors.bg, colors.border, colors.fg).clicked() {
                        export = true;
                    }
                });
                if !note.is_empty() {
                    library::put(ui, &note, widgets::font(11.0 * ZOOM), inner, 3, colors.fg.gamma_multiply(0.85));
                }
                if asking {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        let half = (inner - GAP) / 2.0;
                        let pad = egui::vec2(6.0 * ZOOM, 5.0 * ZOOM);
                        if widgets::button(ui, "Keep mine", widgets::font(TEXT), pad, RADIUS, Some(half), colors.bg, colors.border, colors.fg).clicked() {
                            keep = true;
                        }
                        if widgets::button(ui, "Use file", widgets::font(TEXT), pad, RADIUS, Some(half), colors.bg, colors.border, colors.fg).clicked() {
                            theirs = true;
                        }
                    });
                }
                let hint = "A word or several, then how to say it: spelled as it sounds, or phonemes as /\u{2026}/.";
                library::put(ui, hint, widgets::font(11.0 * ZOOM), inner, 3, colors.fg.gamma_multiply(0.7));
            });
        });
        self.rect = Some(area.response.rect);
        if go.is_some() {
            ctx.request_repaint();
        }
        let done = self.rows.iter().filter(|r| Some(r.id) != editing).map(|r| r.word.as_str());
        self.uses.after(book, done, go);
        if let Some((id, word)) = say {
            if self.playing == Some(id) {
                self.playing = None;
                self.play = Some(None);
            } else {
                self.playing = Some(id);
                let block = self.uses.get(&word).filter(|u| u.0 > 0).map(|u| u.1);
                self.play = Some(Some((word, block)));
            }
            ctx.request_repaint();
        }
        if copy {
            self.copy_asked = true;
            ctx.request_repaint();
        }
        if ask {
            self.waiting = Some(std::time::Instant::now());
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        if undo_click && can_undo {
            self.undo_last();
            ctx.request_repaint();
        }
        if keep {
            self.differ.clear();
            self.note = "Kept yours.".to_owned();
            ctx.request_repaint();
        }
        if theirs {
            self.use_file();
            ctx.request_repaint();
        }
        if pick && self.key.is_some() {
            match pronfile::pick() {
                None => {}
                Some(Ok(text)) => self.import(&text),
                Some(Err(e)) => self.note = e,
            }
            ctx.request_repaint();
        }
        if export && self.key.is_some() {
            self.export(book.filter(|_| !self.all));
            ctx.request_repaint();
        }
        if let Some(id) = remove {
            if self.playing == Some(id) {
                self.playing = None;
                self.play = Some(None);
                ctx.request_repaint();
            }
            self.rows.retain(|r| r.id != id);
            self.dirty = true;
        }
        if add && self.key.is_some() {
            self.next += 1;
            self.rows.push(Row { id: self.next, ..Row::default() });
            self.focus = Some((self.next, false));
            self.filter.clear();
            typing = true;
            ctx.request_repaint();
        }
        // Written once no box has the keyboard, and at once when the list or the panel is left.
        if !typing || close || tab != self.all {
            saved |= self.save(db)?;
        }
        if tab != self.all {
            self.all = tab;
            ctx.request_repaint();
        }
        if close {
            self.open = false;
        }
        Ok(saved)
    }
}

/// A button that cannot be pressed now: as `widgets::button`, dim, and no colour change under the pointer.
fn faded(ui: &mut egui::Ui, label: &str, font: egui::FontId, pad: egui::Vec2, width: f32, colors: &Colors) {
    let galley = widgets::text(ui, label, font, width - 2.0 * pad.x, 1);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, galley.size().y + 2.0 * pad.y), egui::Sense::hover());
    ui.painter().rect(rect, RADIUS, colors.bg, Stroke::new(1.0, colors.border), StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, colors.fg.gamma_multiply(0.35));
}

/// A text box as the search box (html `#sq`): book background, 1 px border, accent under the pointer and while typed in.
fn field(ui: &mut egui::Ui, id: egui::Id, text: &mut String, hint: &str, width: f32, ink: Color32, colors: &Colors) -> egui::Response {
    let frame = egui::Frame::new().fill(colors.bg).stroke(Stroke::new(1.0, colors.border)).corner_radius(RADIUS).inner_margin(egui::Margin::symmetric(8, 5));
    let boxed = frame.show(ui, |ui| {
        egui::TextEdit::singleline(text)
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(widgets::font(TEXT))
            .text_color(ink)
            .hint_text(hint)
            .desired_width((width - 18.0).max(10.0))
            .show(ui)
    });
    let edit = boxed.inner.response.response;
    if boxed.response.hovered() || edit.has_focus() {
        ui.painter().rect_stroke(boxed.response.rect, RADIUS, Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
    }
    edit
}
