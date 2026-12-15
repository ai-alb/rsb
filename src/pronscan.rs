//! `LLM copy` of the pronunciation list (`design.md` D3, LLM words): the words of the book that the voice may get wrong, each
//! with the voice's guess and one sentence, as a prompt for an LLM. Its answer comes back through `LLM paste`. A word is one to
//! check when no dictionary has it. Words on a list, words checked before, cries (`kyaaaak`, `hehe`, `Tatatang`) and words made
//! of known parts (`BlackBroZack`, `hometown`, `happier`: said part by part) are left out.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

use eframe::egui;

use crate::db::Db;
use crate::names::Names;
use crate::phonemize::Phonemizer;
use crate::{blank, chunks, pron, voice, App};

/// Words in one copy.
const BATCH_SIZE: usize = 200;
/// Words in a selection for the right-click `LLM copy`, at most (6).
const MOST_WORDS: usize = 6;
/// Characters of the example sentence, at most.
const EXAMPLE: usize = 160;
/// Database keys: the words checked before (all books), and the words of the last copy.
const CHECKED: &str = "pron_checked";
const BATCH: &str = "pron_batch";
/// The first line of the prompt: a paste that starts with it is the prompt itself, not an answer.
pub const HEADER: &str = "rsbk pronunciation check";

const TITLES: [&str; 6] = ["Mr", "Mrs", "Ms", "Dr", "Prof", "St"];

/// The result of a scan.
pub struct Scan {
    pub prompt: String,
    /// The words in the prompt, lower case.
    pub words: Vec<String>,
    /// All words to check, those of later copies included.
    pub total: usize,
}

/// The form in which words are compared: lower case, plain apostrophe, one space between words.
pub fn name(word: &str) -> String {
    word.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase().replace('\u{2019}', "'")
}

fn list(db: &Db, key: &str) -> Result<String, String> {
    Ok(db.setting(key).map_err(|e| format!("Cannot read the checked words: {e}"))?.unwrap_or_default())
}

fn store(db: &Db, key: &str, value: &str) -> Result<(), String> {
    db.set_setting(key, value).map_err(|e| format!("Cannot save the checked words: {e}"))
}

/// Forget the checked words and the last copy, so that the next copy asks about every word again (settings window).
pub fn clear_checked(db: &Db) -> Result<(), String> {
    store(db, CHECKED, "")?;
    store(db, BATCH, "")
}

/// Keeps the words of a copy until its answer is pasted.
pub fn keep_batch(db: &Db, words: &[String]) -> Result<(), String> {
    store(db, BATCH, &words.join("\n"))
}

/// A whole answer (with `END`) was pasted: the words of the copy that it says nothing about are right, and are not asked again.
/// `answered`: the words of its lines, as `name` gives them. Returns how many were marked.
pub fn mark_checked(db: &Db, answered: &HashSet<String>) -> Result<usize, String> {
    let batch = list(db, BATCH)?;
    let new: Vec<&str> = batch.lines().filter(|w| !answered.contains(*w)).collect();
    if !new.is_empty() {
        let mut checked = list(db, CHECKED)?;
        for word in &new {
            checked.push_str(word);
            checked.push('\n');
        }
        store(db, CHECKED, &checked)?;
    }
    store(db, BATCH, "")?;
    Ok(new.len())
}

/// The words that a copy leaves out: on the list for all books or for this one, or checked before.
fn skipped(db: &Db, book: Option<&str>) -> Result<HashSet<String>, String> {
    let mut out: HashSet<String> = list(db, CHECKED)?.lines().map(str::to_owned).collect();
    let mut rules = list(db, pron::GLOBAL)?;
    if let Some(book) = book {
        rules.push('\n');
        rules.push_str(&list(db, &pron::book_key(book))?);
    }
    out.extend(pron::parse(&rules).into_iter().map(|(word, _)| name(&word)));
    Ok(out)
}

fn joins(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}' | '-')
}

/// The words of a sentence, each with whether it starts the sentence or a quotation. Words next to digits are left out, and so
/// are words of other scripts.
fn words(sentence: &str) -> Vec<(&str, bool)> {
    let chars: Vec<(usize, char)> = sentence.char_indices().collect();
    let part = |k: usize| chars.get(k).is_some_and(|&(_, c)| c.is_alphanumeric() || ('\u{300}'..='\u{36F}').contains(&c));
    let mut out: Vec<(&str, bool)> = Vec::new();
    // Nothing but quotes, brackets and spaces so far, or a mark that ends a sentence or opens a quotation.
    let mut opens = true;
    let mut k = 0;
    while k < chars.len() {
        let (from, c) = chars[k];
        if !part(k) {
            // `Mr. Holt`: the stop of a title ends no sentence.
            let title = c == '.' && out.last().is_some_and(|&(w, _)| TITLES.contains(&w));
            if !title && matches!(c, '.' | '!' | '?' | '\u{2026}' | ':' | '\u{201C}' | '\u{2018}' | '"') {
                opens = true;
            } else if matches!(c, ',' | ';') {
                opens = false;
            }
            k += 1;
            continue;
        }
        let mut end = k + 1;
        while part(end) || (chars.get(end).is_some_and(|&(_, c)| joins(c)) && part(end + 1)) {
            end += 1;
        }
        let to = chars.get(end).map_or(sentence.len(), |&(at, _)| at);
        let mut word = &sentence[from..to];
        // `Jiho's`, `Jiho'll`: the word itself (a rule covers `'s`).
        if let Some(at) = word.rfind(['\'', '\u{2019}']) {
            let tail = word[at..].chars().skip(1).collect::<String>().to_lowercase();
            if matches!(tail.as_str(), "s" | "d" | "ll" | "re" | "ve" | "m") {
                word = &word[..at];
            }
        }
        if word.chars().all(|c| blank::latin(c) || joins(c)) {
            out.push((word, opens));
        }
        opens = false;
        k = end;
    }
    out
}

/// What the book shows of one word.
#[derive(Default)]
struct Seen {
    count: usize,
    /// Times with a capital (not all capitals) in the middle of a sentence, and times in lower case.
    capital: usize,
    lower: usize,
    /// As written: with a capital in a sentence, and the first way seen.
    named: Option<String>,
    first: String,
    /// The sentence, and whether the word has a capital in the middle of it there.
    example: String,
    middle: bool,
}

/// Where `word` is in `chars` as a whole word, in any case: not inside a longer run of letters and digits.
fn whole_word(chars: &[char], word: &[char]) -> Option<usize> {
    if word.is_empty() || word.len() > chars.len() {
        return None;
    }
    let edge = |k: Option<usize>| k.and_then(|k| chars.get(k)).is_none_or(|c| !c.is_alphanumeric());
    (0..=chars.len() - word.len()).find(|&i| {
        chars[i..i + word.len()].iter().zip(word).all(|(a, b)| a.to_lowercase().eq(b.to_lowercase())) && edge(i.checked_sub(1)) && edge(Some(i + word.len()))
    })
}

/// At most about `EXAMPLE` characters of `sentence` round `word`, on one line, without `=` and `|` (they would look like the
/// list). Both cuts are at a space, never through a word, and the asked word stays whole; `\u{2026}` marks a cut end.
fn example(sentence: &str, word: &str) -> String {
    let line = sentence.split_whitespace().collect::<Vec<_>>().join(" ").replace(['=', '|'], " ");
    let chars: Vec<char> = line.chars().collect();
    if chars.len() <= EXAMPLE {
        return line;
    }
    let want: Vec<char> = word.chars().collect();
    let at = whole_word(&chars, &want).unwrap_or(0);
    let space = |k: usize| chars[k].is_whitespace();
    let mut from = at.saturating_sub(EXAMPLE / 2).min(chars.len() - EXAMPLE);
    let mut to = from + EXAMPLE;
    // A start inside a word moves on to the next space, but not past the asked word.
    if from > 0 && !space(from - 1) {
        if let Some(k) = (from..at.max(from)).find(|&k| space(k)) {
            from = k + 1;
        }
    }
    // An end inside a word moves back to the last space after the asked word, else on to the next space.
    if to < chars.len() && !space(to - 1) && !space(to) {
        let floor = (at + want.len()).clamp(from, to);
        to = (floor..to).rev().find(|&k| space(k)).or_else(|| (to..chars.len()).find(|&k| space(k))).unwrap_or(chars.len());
    }
    let text: String = chars[from..to].iter().collect();
    format!("{}{}{}", if from > 0 { "\u{2026}" } else { "" }, text.trim(), if to < chars.len() { "\u{2026}" } else { "" })
}

/// Honorifics that follow a name after a hyphen (`Gyeoul-nim`, `Jin-seok-ssi`).
const HONORIFICS: [&str; 2] = ["nim", "ssi"];

/// A word cut at the hyphen before an honorific: the name and the honorific, else the word whole. A rule for the name works
/// inside the compound (`pron::apply` takes a hyphen as the edge of a word), so the name and the honorific are asked once each.
fn honorific(word: &str) -> Vec<&str> {
    if let Some(at) = word.rfind('-') {
        let (stem, tail) = (&word[..at], &word[at + 1..]);
        if !stem.is_empty() && HONORIFICS.iter().any(|h| tail.eq_ignore_ascii_case(h)) {
            return vec![stem, tail];
        }
    }
    vec![word]
}

/// A word with a lower case letter next to a capital (`BlackBroZack`) cut before each such capital, as the voice cuts it
/// (`tokens.rs` `camel_len`). None when there is no such capital, the word has a hyphen or apostrophe, or a part is one letter.
fn humps(word: &str) -> Option<Vec<&str>> {
    if word.contains(['-', '\'', '\u{2019}']) {
        return None;
    }
    let (mut parts, mut from, mut last) = (Vec::new(), 0, None::<char>);
    for (at, c) in word.char_indices() {
        if c.is_uppercase() && last.is_some_and(char::is_lowercase) {
            parts.push(&word[from..at]);
            from = at;
        }
        last = Some(c);
    }
    if parts.is_empty() {
        return None;
    }
    parts.push(&word[from..]);
    parts.iter().all(|p| p.chars().count() >= 2).then_some(parts)
}

/// A letter three times or more in a row (`kyaaaak`): a cry, not a word to ask about.
fn stretched(word: &str) -> bool {
    let (mut run, mut last) = (0, None::<char>);
    for c in word.chars() {
        if c.is_alphabetic() && last == Some(c) {
            run += 1;
            if run >= 3 {
                return true;
            }
        } else {
            run = 1;
            last = Some(c);
        }
    }
    false
}

/// Every different word of the texts (heading, text).
fn collect(texts: &[(bool, String)]) -> HashMap<String, Seen> {
    let mut all: HashMap<String, Seen> = HashMap::new();
    for (heading, text) in texts {
        for sentence in chunks::sentences(text) {
            for (whole, first) in words(sentence) {
                for (n, word) in honorific(whole).into_iter().enumerate() {
                    let opens = first && n == 0;
                    if word.chars().count() < 2 {
                        continue;
                    }
                    let seen = all.entry(name(word)).or_default();
                    seen.count += 1;
                    let shout = word.chars().all(|c| !c.is_lowercase());
                    let capital = !shout && word.chars().next().is_some_and(char::is_uppercase);
                    // A heading has capitals on every word: they tell nothing.
                    let middle = capital && !opens && !*heading;
                    if middle {
                        seen.capital += 1;
                    } else if word.chars().all(|c| !c.is_uppercase()) {
                        seen.lower += 1;
                    }
                    if capital && seen.named.is_none() {
                        seen.named = Some(word.to_owned());
                    }
                    if seen.count == 1 {
                        seen.first = word.to_owned();
                    }
                    if seen.count == 1 || (middle && !seen.middle) {
                        seen.example = example(sentence, word);
                        seen.middle = middle;
                    }
                }
            }
        }
    }
    all
}

/// A cry made of one syllable said again and again (`hahahaha`, `Tatatang`, `Dudududuk`): a unit of two or three letters three
/// times or more at the start, then a short tail. Twice only for `hehe` (`h` unit, no tail) and `lolol` (`lo` unit, tail of one).
fn echoed(word: &str) -> bool {
    let c: Vec<char> = word.to_lowercase().chars().collect();
    if !c.iter().all(|ch| ch.is_alphabetic()) {
        return false;
    }
    (2..=3).any(|l| {
        if c.len() < 2 * l {
            return false;
        }
        let unit = &c[..l];
        let times = c.chunks_exact(l).take_while(|chunk| chunk.iter().eq(unit.iter())).count();
        let tail = c.len() - times * l;
        tail <= l + 1 && (times >= 3 || (times == 2 && l == 2 && ((unit[0] == 'h' && tail == 0) || (unit[0] == 'l' && unit[1] == 'o'))))
    })
}

/// A known word with `er`, `ier` or `ly` after it (`bigger`, `happier`, `nicely`): the voice has no rule for these endings.
fn suffixed(phonemizer: &Phonemizer, word: &str) -> bool {
    let w = word.to_lowercase();
    let c: Vec<char> = w.chars().collect();
    let n = c.len();
    // The word without its last `k` letters (the endings are plain letters).
    let cutb = |k: usize| &w[..w.len() - k];
    let known = |s: &str| phonemizer.knows(s);
    n > 4
        && ((w.ends_with("ier") && known(&format!("{}y", cutb(3))))
            || (w.ends_with("er") && (known(cutb(2)) || known(cutb(1)) || (n > 5 && c[n - 3] == c[n - 4] && "bdgklmnprstvz".contains(c[n - 3]) && known(cutb(3)))))
            || (w.ends_with("ly") && known(cutb(2))))
}

/// `c` is one to `parts` known words one after the other, each of three letters or more (the way of wordninja: a split into the
/// fewest known words). Looked up as the voice looks a word up.
fn split_in(phonemizer: &Phonemizer, c: &[char], parts: usize) -> bool {
    if c.len() < 3 {
        return false;
    }
    if phonemizer.knows(&c.iter().collect::<String>()) {
        return true;
    }
    parts > 1 && c.len() >= 6 && (3..=c.len() - 3).any(|end| phonemizer.knows(&c[..end].iter().collect::<String>()) && split_in(phonemizer, &c[end..], parts - 1))
}

/// Two or three known words written as one (`hometown`, `northwest`, `airstrikes`): the voice says it part by part.
fn joined(phonemizer: &Phonemizer, word: &str) -> bool {
    let c: Vec<char> = word.to_lowercase().chars().collect();
    (6..=30).contains(&c.len()) && c.iter().all(|ch| ch.is_alphabetic()) && split_in(phonemizer, &c, 3)
}

/// The word is in a dictionary, or (written in lower case) has a known ending (`suffixed`) or is made of known words (`joined`).
/// A name written with a capital is not: `Krueger` = `kru` + `eger`, `Crochen` = `croc` + `hen` are not said as their parts.
fn known_part(phonemizer: &Phonemizer, part: &str) -> bool {
    phonemizer.knows(part) || (part.chars().next().is_some_and(char::is_lowercase) && (suffixed(phonemizer, part) || joined(phonemizer, part)))
}

/// The word is in a dictionary as the voice looks it up, or each of its parts is: cut at the capitals inside it (`humps`), or at
/// the hyphens, and each of those parts also cut at the capitals (`Korean-AmericanAlliance`).
fn answered(phonemizer: &Phonemizer, word: &str) -> bool {
    let whole = |w: &str| known_part(phonemizer, w) || humps(w).is_some_and(|parts| parts.iter().all(|p| known_part(phonemizer, p)));
    whole(word) || (word.contains('-') && word.split('-').all(whole))
}

/// The rules of the prompt, after its first line (`HEADER`). The symbols are the ones the British dictionaries and the voice share
/// (checked against `gb_gold.json`, `gb_silver.json` and the `config.json` vocab).
const RULES: &str = "\
A British English text-to-speech voice reads a book. Below are words from it that it may say wrongly. Each has: how often it \
comes in the book, the sounds the voice uses now (its guess) and a sentence from the book.\n\
Decide how each word is really said (British English; a name as its owner says it, as near as the symbols allow) and compare \
it with the guess.\n\n\
ANSWER\n\
- Answer for the words whose guess is wrong. Leave out the words whose guess is right.\n\
- A word you cannot tell: write a question mark in place of the sounds (Word = ?). Never make up sounds.\n\
- One line per word, all in one code block, nothing else:\n\
Word = /sounds/\n\
- Write the word exactly as listed. Write the sounds with the symbols below only: never eɪ aɪ əʊ aʊ ɔɪ, never plain g, r or e.\n\
- The last line of the code block is END. Write END even when no guess is wrong.\n\n\
SYMBOLS\n\
Consonants: b d f h j k l m n p s t v w z ð ŋ ɡ ɹ ʃ ʒ θ. j is y in yes. ɹ is r. ɡ is g (this special letter). \
ʤ is j in judge. ʧ is ch in chat.\n\
Short vowels: ɪ kit, ɛ dress, a trap, ɒ lot, ʌ strut, ʊ foot, ə about, ᵊ a very short schwa (bottle), i the end of happy, \
u the vowel of influence.\n\
Long vowels: iː fleece, uː goose, ɑː palm, ɔː thought, ɜː nurse, ɛː square.\n\
Diphthongs: A face, I price, Q goat, W mouth, Y boy, ɪə near, ʊə cure.\n\
Stress: ˈ goes before the stressed vowel, ˌ before a vowel with second stress. No other marks. No spaces unless the word is \
several words.\n\
Example: Jiho = /ʤˈiːhQ/\n\n\
Words (word | times | guess | sentence):\n";

/// The prompt of an LLM chat alone: its rules, no words (the `L` key, the menu and the panel button).
pub fn prompt_text() -> String {
    format!("{HEADER}\n{RULES}")
}

/// The rows (word | times | guess | sentence) for each of `found` (key, word as written, times, sentence), after the rules of the
/// prompt when `with_prompt` (the scan of the whole book), alone when one word is copied (the rules were copied once).
fn prompt_for(folder: &Path, phonemizer: &Phonemizer, found: &[(String, String, usize, String)], with_prompt: bool) -> Result<String, String> {
    let [dll, _model, _config, _gold, _silver, names_model, names_json, _tags] = voice::FILES.map(|file| folder.join(file));
    let read = |file: &Path| std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()));
    let mut names = Names::load(voice::environment(&dll)?, &names_model, &read(&names_json)?)?;
    let mut prompt = if with_prompt { prompt_text() } else { String::new() };
    for (_, written, count, example) in found {
        let guess = phonemizer.phonemize(written, &[], Some(&mut names));
        prompt.push_str(&format!("{written} | {count} | /{}/ | {example}\n", guess.trim()));
    }
    Ok(prompt)
}

fn scan(folder: &Path, texts: &[(bool, String)], skip: &HashSet<String>) -> Result<Scan, String> {
    let [_dll, _model, _config, gold, silver, _names_model, _names_json, tags] = voice::FILES.map(|file| folder.join(file));
    let read = |file: &Path| std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()));
    let (gold, silver) = (read(&gold)?, read(&silver)?);
    let phonemizer = Phonemizer::load(&gold, &silver, &read(&tags)?)?;
    let mut found: Vec<(String, String, usize, String)> = Vec::new();
    for (key, seen) in collect(texts) {
        if skip.contains(&key) || stretched(&key) || echoed(&key) {
            continue;
        }
        let written = match (&seen.named, seen.lower > seen.capital) {
            (Some(named), false) => named.clone(),
            (_, true) => key.clone(),
            (None, false) => seen.first.clone(),
        };
        if !answered(&phonemizer, &written) {
            found.push((key, written, seen.count, seen.example));
        }
    }
    let total = found.len();
    found.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    found.truncate(BATCH_SIZE);
    if found.is_empty() {
        return Ok(Scan { prompt: String::new(), words: Vec::new(), total });
    }
    let prompt = prompt_for(folder, &phonemizer, &found, true)?;
    Ok(Scan { prompt, words: found.into_iter().map(|f| f.0).collect(), total })
}

impl App {
    /// `LLM copy` was pressed: the words of the whole book are looked over on a thread; the panel takes the result.
    pub fn scan_words(&mut self, ctx: &egui::Context) {
        let Some(book) = &self.book else { return };
        if book.partial {
            self.message = Some(("Still loading the book.".to_owned(), Instant::now()));
            return;
        }
        // The rows on screen count as rules.
        self.save_pron();
        let Some(db) = &self.db else { return };
        let skip = match skipped(db, self.path.as_deref()) {
            Ok(skip) => skip,
            Err(e) => {
                self.message = Some((e, Instant::now()));
                return;
            }
        };
        let Some(spoken) = self.spoken_texts() else { return };
        let texts: Vec<(bool, String)> = self.book.as_ref().map_or_else(Vec::new, |book| book.blocks.iter().zip(spoken.iter()).map(|(b, t)| (b.heading, t.clone())).collect());
        let job = start(ctx, self.voice.folder(), texts, skip);
        self.pronbox.scanning(job);
    }
}

fn start(ctx: &egui::Context, folder: PathBuf, texts: Vec<(bool, String)>, skip: HashSet<String>) -> Receiver<Result<Scan, String>> {
    let (send, receive) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = send.send(scan(&folder, &texts, &skip));
        ctx.request_repaint();
    });
    receive
}

/// The words of a selection for the right-click `LLM copy`: one to `MOST_WORDS`, as written.
fn pick(selection: &str) -> Option<Vec<String>> {
    let found: Vec<String> = words(selection).into_iter().map(|(word, _)| word.to_owned()).collect();
    (!found.is_empty() && found.len() <= MOST_WORDS).then_some(found)
}

/// How often the book has the words of `phrase` one after the other (in any case), and the first sentence that has them.
fn find(texts: &[(bool, String)], phrase: &[String]) -> (usize, String) {
    let want: Vec<String> = phrase.iter().map(|w| name(w)).collect();
    let (mut count, mut first) = (0usize, String::new());
    for (_, text) in texts {
        for sentence in chunks::sentences(text) {
            let seen = words(sentence);
            let hits = seen.windows(want.len()).filter(|run| run.iter().zip(&want).all(|(&(word, _), key)| name(word) == *key)).count();
            if hits > 0 {
                if count == 0 {
                    first = example(sentence, &phrase[0]);
                }
                count += hits;
            }
        }
    }
    (count, first)
}

/// The row of one selected word (or up to `MOST_WORDS`), without the rules: it has the times and the first sentence of the book.
fn one(folder: &Path, texts: &[(bool, String)], phrase: &[String], written: Option<String>) -> Result<Scan, String> {
    let [_dll, _model, _config, gold, silver, _names_model, _names_json, tags] = voice::FILES.map(|file| folder.join(file));
    let read = |file: &Path| std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()));
    let (gold, silver) = (read(&gold)?, read(&silver)?);
    let phonemizer = Phonemizer::load(&gold, &silver, &read(&tags)?)?;
    let (count, sentence) = find(texts, phrase);
    // A row's word goes in as written (`Dr. Wu`), so that the answer finds the row.
    let written = written.unwrap_or_else(|| phrase.join(" "));
    let found = vec![(name(&written), written, count.max(1), sentence)];
    Ok(Scan { prompt: prompt_for(folder, &phonemizer, &found, false)?, words: Vec::new(), total: 1 })
}

impl App {
    /// `LLM word` (right-click menu, `P`, the `LLM` button of a row): the row of the selected word, with its sentence in the book,
    /// goes on the clipboard. The rules are copied apart (`copy_prompt`).
    pub fn word_copy(&mut self, ctx: &egui::Context, selection: &str, written: Option<&str>) {
        let Some(book) = &self.book else { return };
        if book.partial {
            self.message = Some(("Still loading the book.".to_owned(), Instant::now()));
            return;
        }
        let Some(phrase) = pick(selection) else {
            self.message = Some(("Select one to six words.".to_owned(), Instant::now()));
            return;
        };
        if self.word_job.is_some() {
            self.message = Some(("Still looking up the last word.".to_owned(), Instant::now()));
            return;
        }
        let Some(spoken) = self.spoken_texts() else { return };
        let texts: Vec<(bool, String)> = self.book.as_ref().map_or_else(Vec::new, |book| book.blocks.iter().zip(spoken.iter()).map(|(b, t)| (b.heading, t.clone())).collect());
        let (send, receive) = mpsc::channel();
        let (ctx, folder) = (ctx.clone(), self.voice.folder());
        let written = written.map(str::to_owned);
        std::thread::spawn(move || {
            let _ = send.send(one(&folder, &texts, &phrase, written));
            ctx.request_repaint();
        });
        self.word_job = Some(receive);
        self.message = Some(("Looking up the word\u{2026}".to_owned(), Instant::now()));
    }

    /// The prompt alone goes on the clipboard: paste it once at the start of an LLM chat, then the words.
    pub fn copy_prompt(&mut self, ctx: &egui::Context) {
        ctx.copy_text(prompt_text());
        self.message = Some(("Copied the prompt. Paste it once into the LLM chat, then the words.".to_owned(), Instant::now()));
    }

    /// Once a frame: the lookup of `word_copy` has ended, and the row goes on the clipboard.
    pub fn word_copied(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.word_job else { return };
        let result = match job.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("the lookup stopped".to_owned()),
            Ok(result) => result,
        };
        self.word_job = None;
        let note = match result {
            Err(e) => format!("Cannot look up the word: {e}"),
            // The answer is about this word only: it marks no word of an earlier copy as checked.
            Ok(found) => match self.db.as_ref().map_or(Ok(()), |db| keep_batch(db, &[])) {
                Err(e) => e,
                Ok(()) => {
                    ctx.copy_text(found.prompt);
                    "Copied the word. Paste it into the LLM chat, then LLM paste in the pronunciation list.".to_owned()
                }
            },
        };
        self.message = Some((note, Instant::now()));
    }
}
