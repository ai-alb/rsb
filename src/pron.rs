//! Read aloud: the pronunciation list (`design.md` D3, P3 P4 P8). A rule is `word = said`, one per line, in the database under
//! `pron_global` (all books) and `pron_book:<path>` (one book, wins over the global one). The word is swapped for what is said
//! before the voice phonemizes the text. Whole words, any case, longest rule first, also with `s` or `'s` after the word.
//! `word = /phonemes/` gives the sound itself: a mark stands for the word up to the phonemizer (`phonemize.rs`), which puts the
//! sound there, so the sentence round it is read as before.

use std::collections::HashMap;
use std::sync::RwLock;

use crate::db::Db;
use crate::lexicon::Lexicon;

/// The marks of the `/phonemes/` rules: Deseret capitals. Books do not use them, and to the steps before the sounds
/// (`abbr.rs`, `years.rs`, the tokenizer) each is a word of one capital letter.
const MARK: u32 = 0x10400;
const MARKS: usize = 40;

/// What `'d`, `'ll`, ... add to the sound of a `/phonemes/` rule: the tokenizer would keep them and the mark as one word.
const CLITICS: [(&str, &str); 5] = [("d", "d"), ("ll", "\u{259}l"), ("m", "m"), ("re", "\u{259}"), ("ve", "v")];

/// The number of the sound that the mark `c` stands for.
pub fn mark(c: char) -> Option<usize> {
    (c as u32).checked_sub(MARK).map(|n| n as usize).filter(|n| *n < MARKS)
}

/// The database key of the list for all books.
pub const GLOBAL: &str = "pron_global";

/// The database key of the list of one book.
pub fn book_key(path: &str) -> String {
    format!("pron_book:{path}")
}

/// One rule: the word in lower case (one space between the words of a rule of several words) and what is said instead:
/// a respelling, or with `sounds` the phonemes.
#[derive(Clone)]
pub struct Rule {
    word: Vec<char>,
    said: String,
    sounds: bool,
}

/// The rules of the reading that runs. `set` replaces them when a reading starts; `apply` reads them on the reading thread.
static RULES: RwLock<Vec<Rule>> = RwLock::new(Vec::new());

pub fn set(rules: Vec<Rule>) {
    if let Ok(mut now) = RULES.write() {
        *now = rules;
    }
}

/// The `word = said` lines of a list. Lines without `=`, with an empty side or starting with `#` are left out.
pub fn parse(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.starts_with('#') {
                return None;
            }
            let (word, said) = line.split_once('=')?;
            let word = word.split_whitespace().collect::<Vec<_>>().join(" ");
            let said = said.trim();
            (!word.is_empty() && !said.is_empty()).then(|| (word, said.to_owned()))
        })
        .collect()
}

/// The rules for a reading of `book`: the global list, then the list of the book (its rule wins for the same word), longest word
/// first. A right side that starts with `/` and is not `/phonemes/` is left out.
pub fn load(db: Option<&Db>, book: Option<&str>) -> Vec<Rule> {
    let read = |key: &str| db.and_then(|d| d.setting(key).ok().flatten()).unwrap_or_default();
    let mut lists = vec![read(GLOBAL)];
    if let Some(book) = book {
        lists.push(read(&book_key(book)));
    }
    let mut by_word: HashMap<String, String> = HashMap::new();
    for list in &lists {
        for (word, said) in parse(list) {
            by_word.insert(same(&word), said);
        }
    }
    let mut rules: Vec<Rule> = by_word
        .into_iter()
        .filter_map(|(word, said)| {
            let word = word.chars().collect();
            if !said.starts_with('/') {
                return Some(Rule { word, said, sounds: false });
            }
            let inner = said.strip_prefix('/')?.strip_suffix('/')?.trim();
            (!inner.is_empty()).then(|| Rule { word, said: inner.to_owned(), sounds: true })
        })
        .collect();
    rules.sort_by(|a, b| b.word.len().cmp(&a.word.len()).then_with(|| a.word.cmp(&b.word)));
    rules
}

/// Books write `\u{2019}` where a typed rule has `'`: both are one letter to a rule.
fn apostrophe(c: char) -> char {
    if c == '\u{2019}' {
        '\''
    } else {
        c
    }
}

/// A word as the rules are matched: `key` with one kind of apostrophe, so that `O'Brien` and `O\u{2019}Brien` are one word (R45).
pub fn same(word: &str) -> String {
    key(word).chars().map(apostrophe).collect()
}

/// A word as a rule has it: lower case, one space between words.
pub fn key(word: &str) -> String {
    word.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// The end of the rule's word in `chars` from `at`, with the `s` or `'s` after it (`Jiho's`), when the word is there as a whole word.
/// Any case; a space in the rule is one or more white space characters of the text.
fn match_at(chars: &[char], at: usize, word: &[char]) -> Option<(usize, String)> {
    let mut i = at;
    for &w in word {
        if w == ' ' {
            if !chars.get(i)?.is_whitespace() {
                return None;
            }
            while chars.get(i).is_some_and(|c| c.is_whitespace()) {
                i += 1;
            }
        } else {
            let mut low = chars.get(i)?.to_lowercase();
            if low.next().map(apostrophe) != Some(apostrophe(w)) || low.next().is_some() {
                return None;
            }
            i += 1;
        }
    }
    let edge = |k: usize| chars.get(k).is_none_or(|c| !c.is_alphanumeric());
    if edge(i) {
        return Some((i, String::new()));
    }
    let tail = match (chars.get(i).copied(), chars.get(i + 1).copied()) {
        (Some('\'' | '\u{2019}'), Some('s')) => 2,
        (Some('s'), _) => 1,
        _ => return None,
    };
    edge(i + tail).then(|| (i + tail, chars[i..i + tail].iter().collect()))
}

/// How often each of `words` (lower case, one space between words) is in `texts`, and the first text that has it. Matched as
/// `apply` matches, each word on its own. One pass over the texts: the words are filed under their first letter.
pub fn uses(texts: &[String], words: &[String]) -> Vec<(usize, usize)> {
    let words: Vec<Vec<char>> = words.iter().map(|w| w.chars().collect()).collect();
    let mut by_first: HashMap<char, Vec<usize>> = HashMap::new();
    for (n, word) in words.iter().enumerate() {
        if let Some(&c) = word.first() {
            by_first.entry(apostrophe(c)).or_default().push(n);
        }
    }
    let mut found = vec![(0usize, 0usize); words.len()];
    for (at, text) in texts.iter().enumerate() {
        let chars: Vec<char> = text.chars().collect();
        for i in 0..chars.len() {
            if i > 0 && chars[i - 1].is_alphanumeric() {
                continue;
            }
            let Some(list) = chars[i].to_lowercase().next().and_then(|c| by_first.get(&apostrophe(c))) else { continue };
            for &n in list {
                if match_at(&chars, i, &words[n]).is_some() {
                    if found[n].0 == 0 {
                        found[n].1 = at;
                    }
                    found[n].0 += 1;
                }
            }
        }
    }
    found
}

/// What the play button of a rule reads: the first sentence of `block` (the first block of the book with the word) that
/// has `word`, else a short sentence round it.
pub fn sample(block: &str, word: &str) -> String {
    let want = [key(word)];
    crate::chunks::sentences(block)
        .into_iter()
        .find(|s| uses(&[(*s).to_owned()], &want).first().is_some_and(|u| u.0 > 0))
        .map_or_else(|| format!("The word is {word}."), str::to_owned)
}

/// Where `word` first is in `text`, as bytes: the way a rule matches it (whole word, any case, an `s` or `'s` after it goes with it).
/// The play button of a row says only this part (`readbox.rs` `say`).
pub fn place(text: &str, word: &str) -> Option<(usize, usize)> {
    let word: Vec<char> = key(word).chars().collect();
    if word.is_empty() {
        return None;
    }
    let (chars, at): (Vec<char>, Vec<usize>) = text.char_indices().map(|(i, c)| (c, i)).unzip();
    (0..chars.len()).filter(|&i| i == 0 || !chars[i - 1].is_alphanumeric()).find_map(|i| {
        let (end, _) = match_at(&chars, i, &word)?;
        Some((at[i], at.get(end).copied().unwrap_or(text.len())))
    })
}

/// The word for a new rule from selected text: without the marks round it and a closing `'s` (a rule covers it). None:
/// nothing is left, or more than six words.
pub fn picked(selection: &str) -> Option<String> {
    let line = selection.split_whitespace().collect::<Vec<_>>().join(" ");
    let word = line.trim_matches(|c: char| !c.is_alphanumeric());
    let word = word.strip_suffix("'s").or_else(|| word.strip_suffix("\u{2019}s")).unwrap_or(word);
    (!word.is_empty() && word.split(' ').count() <= 6 && !word.contains('=')).then(|| word.to_owned())
}

/// `'d`, `'ll`, `'m`, `'re`, `'ve` at `at`: where it ends and what it sounds like.
fn clitic(chars: &[char], at: usize) -> Option<(usize, &'static str)> {
    if !matches!(chars.get(at), Some('\'' | '\u{2019}')) {
        return None;
    }
    let rest: String = chars[at + 1..].iter().take_while(|c| c.is_alphanumeric()).collect();
    CLITICS.iter().find(|c| rest.eq_ignore_ascii_case(c.0)).map(|c| (at + 1 + c.0.len(), c.1))
}

/// The text with each word of a rule swapped for what the rule says, and the sounds that the marks in it stand for. One pass
/// over the text, so what a rule says is never matched by another rule. `known`: the voice has this phoneme; a `/phonemes/`
/// rule with another one is not used.
pub fn apply(text: &str, known: impl Fn(char) -> bool) -> (String, Vec<String>) {
    let mut sounds: Vec<String> = Vec::new();
    let Ok(rules) = RULES.read() else { return (text.to_owned(), sounds) };
    if rules.is_empty() {
        return (text.to_owned(), sounds);
    }
    let usable: Vec<&Rule> = rules.iter().filter(|r| !r.sounds || r.said.chars().all(|c| c == ' ' || known(c))).collect();
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 16);
    let mut i = 0;
    while i < chars.len() {
        if i == 0 || !chars[i - 1].is_alphanumeric() {
            if let Some((mut end, tail, rule)) = usable.iter().find_map(|r| match_at(&chars, i, &r.word).map(|(end, tail)| (end, tail, *r))) {
                if !rule.sounds {
                    out.push_str(&rule.said);
                    out.push_str(&tail);
                    i = end;
                    continue;
                }
                let mut sound = rule.said.clone();
                if !tail.is_empty() {
                    sound = Lexicon::add_s(sound).unwrap_or_else(|| rule.said.clone());
                } else if let Some((after, more)) = clitic(&chars, end) {
                    sound.push_str(more);
                    end = after;
                }
                let n = sounds.iter().position(|s| *s == sound).unwrap_or_else(|| {
                    sounds.push(sound);
                    sounds.len() - 1
                });
                // Past the last mark (40 different sounds in one text) the word stays as it is.
                if let Some(c) = u32::try_from(n).ok().filter(|_| n < MARKS).and_then(|n| char::from_u32(MARK + n)) {
                    out.push(c);
                    i = end;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    (out, sounds)
}
