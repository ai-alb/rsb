//! The pronunciation list panel (`design.md` D3, row layout A): opened from its button in the bar, closed by its cross only.
//! Not in the html, which has one text box in the read aloud dialog; the panel looks like its search panel (CSS 148-160), the
//! tabs like the contents tabs (50-53). One row per rule, `word | spoken as | x`, for this book or for all books. A row with a
//! fault is marked and not saved. `LLM paste` adds the rules of an LLM answer (existing words win), `Undo last paste` takes
//! them out again. `LLM copy` puts the words to check on the clipboard (`pronscan.rs`). `Import…` adds the rules of a text
//! file (`pronfile.rs`), asking where a word has another rule there; `Export…` writes the list on show. Under each row: how
//! often the book has the word, a click goes to the first place. The add key puts the selected word in a new row (`add_word`).
//! `LLM` on a row copies a prompt for that word only. A row from `LLM paste` shows `new` until it is played or edited.
//! Here: the panel's state, reading and writing the list. `merge.rs`: paste, import, export, undo. `draw.rs`: the drawing.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, TryRecvError};

use eframe::egui;

use crate::db::Db;
use crate::g2p::{self, Json};
use crate::pron;
use crate::pronscan::{self, Scan};
use crate::pronuse::Uses;

mod draw;
mod merge;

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
    /// Height of each row as last drawn, with the space below it, by row id (`draw.rs`: rows far off screen are not drawn).
    heights: HashMap<u64, f32>,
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
    /// The `LLM` button of a row was pressed: its word. The app has the book.
    row_copy: Option<String>,
    /// That word as words are compared: the next paste may change its rule.
    asked: Option<String>,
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
    /// The rows that an LLM answer made or changed and the user has not played or edited since: they show `new` (P5).
    news: HashSet<u64>,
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
    /// `Copy prompt` was pressed: the app puts the rules of the prompt on the clipboard.
    prompt_asked: bool,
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
            if found.is_none() && !seen.insert(crate::pron::same(&word)) {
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

    /// The answer of the next `LLM paste` is for `word` (its row was just copied).
    pub fn asking(&mut self, word: &str) {
        self.asked = Some(pronscan::name(word));
        self.note = format!("LLM paste puts the answer in the row of {}.", word.trim());
    }

    /// The `Copy prompt` button was pressed since the last call.
    pub fn take_prompt(&mut self) -> bool {
        std::mem::take(&mut self.prompt_asked)
    }

    /// A pressed `LLM` button of a row, once.
    pub fn take_row_copy(&mut self) -> Option<String> {
        self.row_copy.take()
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
                self.asked = None;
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
        self.heights.clear();
        self.filter.clear();
        self.dirty = false;
        self.focus = None;
        self.undo.clear();
        self.news.clear();
        self.replaced.clear();
        self.differ.clear();
        self.asked = None;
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
}
