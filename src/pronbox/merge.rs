//! What changes the pronunciation list as a whole: an LLM answer (`LLM paste`), an imported file, `Export…` and the undo.

use std::collections::{HashMap, HashSet};

use crate::db::Db;
use crate::{pron, pronfile, pronpaste, pronscan};

use super::{fault, PronBox, Row};

impl PronBox {
    /// Adds the rules of an LLM answer to the list on show: one line per word, a word that is there already keeps its rule (yours
    /// wins), a line with a fault (no such sound) is refused. The rows added can be taken out again (`undo_last`). A whole
    /// answer (with `END`) also marks the other words of the last copy as checked.
    pub(super) fn paste(&mut self, text: &str, db: Option<&Db>) -> Result<(), String> {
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
    pub(super) fn import(&mut self, text: &str) {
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
    pub(super) fn use_file(&mut self) {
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
    pub(super) fn export(&mut self, book: Option<&str>) {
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
    pub(super) fn undo_last(&mut self) {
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
}
