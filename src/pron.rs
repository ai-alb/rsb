//! Read aloud: the pronunciation list (`design.md` D3, P3 P4 P8). A rule is `word = said`, one per line, in the database under
//! `pron_global` (all books) and `pron_book:<path>` (one book, wins over the global one). The word is swapped for what is said
//! before the voice phonemizes the text. Whole words, any case, longest rule first, also with `s` or `'s` after the word.

use std::collections::HashMap;
use std::sync::RwLock;

use crate::db::Db;

/// The database key of the list for all books.
pub const GLOBAL: &str = "pron_global";

/// The database key of the list of one book.
pub fn book_key(path: &str) -> String {
    format!("pron_book:{path}")
}

/// One rule: the word in lower case (one space between the words of a rule of several words) and what is said instead.
#[derive(Clone)]
pub struct Rule {
    word: Vec<char>,
    said: String,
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
/// first. A rule with `/phonemes/` on the right is not applied yet (`design.md` D3, next slice).
pub fn load(db: Option<&Db>, book: Option<&str>) -> Vec<Rule> {
    let read = |key: &str| db.and_then(|d| d.setting(key).ok().flatten()).unwrap_or_default();
    let mut lists = vec![read(GLOBAL)];
    if let Some(book) = book {
        lists.push(read(&book_key(book)));
    }
    let mut by_word: HashMap<String, String> = HashMap::new();
    for list in &lists {
        for (word, said) in parse(list) {
            by_word.insert(word.to_lowercase(), said);
        }
    }
    let mut rules: Vec<Rule> = by_word.into_iter().filter(|(_, said)| !said.starts_with('/')).map(|(word, said)| Rule { word: word.chars().collect(), said }).collect();
    rules.sort_by(|a, b| b.word.len().cmp(&a.word.len()).then_with(|| a.word.cmp(&b.word)));
    rules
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
            if low.next() != Some(w) || low.next().is_some() {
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

/// The text with each word of a rule swapped for what the rule says. One pass over the text, so what a rule says is never matched
/// by another rule.
pub fn apply(text: &str) -> String {
    let Ok(rules) = RULES.read() else { return text.to_owned() };
    if rules.is_empty() {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 16);
    let mut i = 0;
    while i < chars.len() {
        if i == 0 || !chars[i - 1].is_alphanumeric() {
            if let Some((end, tail, rule)) = rules.iter().find_map(|r| match_at(&chars, i, &r.word).map(|(end, tail)| (end, tail, r))) {
                out.push_str(&rule.said);
                out.push_str(&tail);
                i = end;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}
