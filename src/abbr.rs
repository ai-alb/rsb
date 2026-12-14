//! Abbreviations read as the word they stand for (`Fig.` = figure, `Jan. 5` = January 5, `Prof. Lee` = Professor Lee). A text swap
//! before the phonemes, one word for one word, so that the words of the text still match the words said. The sentence cut leaves
//! them alone too (`keeps`). British forms.

use crate::words;

#[derive(Clone, Copy)]
enum Kind {
    /// A title: only before a name (a capital), never ends a sentence (`Prof. Lee`).
    Title,
    /// Ends a sentence only when a capital follows (`Elm Ave. Then`).
    Guard,
    /// Only before a digit (`Jan. 5`, `No. 5`).
    Digit,
}

/// Lower case abbreviation without the full stop, the word said, the kind.
const TABLE: &[(&str, &str, Kind)] = &[
    ("prof", "Professor", Kind::Title),
    ("gen", "General", Kind::Title),
    ("capt", "Captain", Kind::Title),
    ("sgt", "Sergeant", Kind::Title),
    ("lt", "Lieutenant", Kind::Title),
    ("rt", "Right", Kind::Title),
    ("hon", "Honourable", Kind::Title),
    ("col", "Colonel", Kind::Title),
    ("rev", "Reverend", Kind::Title),
    ("gov", "Governor", Kind::Title),
    ("sen", "Senator", Kind::Title),
    ("rep", "Representative", Kind::Title),
    ("adm", "Admiral", Kind::Title),
    ("maj", "Major", Kind::Title),
    ("cmdr", "Commander", Kind::Title),
    ("cpl", "Corporal", Kind::Title),
    ("mt", "Mount", Kind::Title),
    ("jr", "Junior", Kind::Guard),
    ("sr", "Senior", Kind::Guard),
    ("co", "Company", Kind::Guard),
    ("corp", "Corporation", Kind::Guard),
    ("ltd", "Limited", Kind::Guard),
    ("bros", "Brothers", Kind::Guard),
    ("fig", "Figure", Kind::Guard),
    ("figs", "Figures", Kind::Guard),
    ("vol", "volume", Kind::Guard),
    ("vols", "volumes", Kind::Guard),
    ("approx", "approximately", Kind::Guard),
    ("ext", "extension", Kind::Guard),
    ("ave", "Avenue", Kind::Guard),
    ("dept", "department", Kind::Guard),
    ("no", "number", Kind::Digit),
    ("jan", "January", Kind::Digit),
    ("feb", "February", Kind::Digit),
    ("mar", "March", Kind::Digit),
    ("apr", "April", Kind::Digit),
    ("jun", "June", Kind::Digit),
    ("jul", "July", Kind::Digit),
    ("aug", "August", Kind::Digit),
    ("sep", "September", Kind::Digit),
    ("sept", "September", Kind::Digit),
    ("oct", "October", Kind::Digit),
    ("nov", "November", Kind::Digit),
    ("dec", "December", Kind::Digit),
];

/// Marks before a word and after the full stop of an abbreviation.
const OPEN: &[char] = &['(', '[', '{', '"', '\'', '\u{201C}', '\u{2018}'];
const SHUT: &[char] = &[')', ']', '}', '"', '\'', ',', ';', ':', '\u{201D}', '\u{2019}'];

/// The first character of a chunk after the marks before it.
fn first(chunk: &str) -> Option<char> {
    chunk.trim_start_matches(OPEN).chars().next()
}

/// The full stop after `word` (without it) is not the end of a sentence; `next`: the first character of the next word.
pub fn keeps(word: &str, next: Option<char>) -> bool {
    let key = word.to_lowercase();
    if key == "st" {
        return true;
    }
    match TABLE.iter().find(|e| e.0 == key) {
        Some(&(_, _, Kind::Title)) => true,
        Some(&(_, _, Kind::Guard)) => !next.is_some_and(char::is_uppercase),
        Some(&(_, _, Kind::Digit)) => next.is_some_and(|c| c.is_ascii_digit()),
        None => false,
    }
}

/// The text with each abbreviation of the table spelled out. `etc.` at the end of a sentence gets a second full stop, so that the
/// sentence has its stop (the token `etc.` keeps its own).
pub fn fix(text: &str) -> String {
    let found = words::text_words(text);
    let mut out = String::with_capacity(text.len() + 16);
    let mut done = 0;
    for (k, &(a, b)) in found.iter().enumerate() {
        let prev = k.checked_sub(1).map(|j| &text[found[j].0..found[j].1]);
        let next = found.get(k + 1).map(|&(x, y)| &text[x..y]);
        if let Some(new) = swap(&text[a..b], prev, next) {
            out.push_str(&text[done..a]);
            out.push_str(&new);
            done = b;
        }
    }
    out.push_str(&text[done..]);
    out
}

/// What one chunk of the text (between white space) is spelled as, None when it stays.
fn swap(chunk: &str, prev: Option<&str>, next: Option<&str>) -> Option<String> {
    let lead = chunk.len() - chunk.trim_start_matches(OPEN).len();
    let rest = &chunk[lead..];
    let end = rest.find(|c: char| !c.is_alphabetic()).unwrap_or(rest.len());
    let (word, tail) = rest.split_at(end);
    // One full stop, then only closing marks: not `...`, not `U.S.`.
    // A capital letter alone with no mark at all (`F`, a line of its own): the same, two full stops.
    if tail.is_empty() && next.is_none() && word.len() == 1 && word.chars().all(|c| c.is_ascii_uppercase()) {
        return Some(format!("{chunk}.."));
    }
    let marks = tail.strip_prefix('.')?;
    if word.is_empty() || !marks.chars().all(|c| SHUT.contains(&c)) {
        return None;
    }
    // A capital letter alone that ends the text (`F.`): the token keeps its full stop and the sentence has none, so the model got no
    // end mark and said `F` with a tail (`AeFre`, user 2026-12-14). A second full stop gives it one, as for `etc.`.
    if marks.is_empty() && next.is_none() && word.len() == 1 && word.chars().all(|c| c.is_ascii_uppercase()) {
        return Some(format!("{chunk}."));
    }
    let key = word.to_lowercase();
    let capital = |s: Option<&str>| s.and_then(first).is_some_and(char::is_uppercase);
    // A sentence ends here: a capital follows, or the text ends.
    let ends = marks.is_empty() && (next.is_none() || capital(next));
    let (say, keep) = if key == "etc" {
        return ends.then(|| format!("{chunk}."));
    } else if key == "st" {
        // `St. Mary` = Saint, `Baker St.` = Street.
        let after_name = capital(prev);
        if capital(next) && !after_name {
            ("Saint", false)
        } else if after_name {
            ("Street", true)
        } else {
            return None;
        }
    } else {
        let &(_, say, kind) = TABLE.iter().find(|e| e.0 == key)?;
        match kind {
            Kind::Title if capital(next) => (say, false),
            Kind::Title => return None,
            Kind::Guard => (say, true),
            Kind::Digit if next.and_then(first).is_some_and(|c| c.is_ascii_digit()) => (say, false),
            Kind::Digit => return None,
        }
    };
    let stop = if keep && ends { "." } else { "" };
    Some(format!("{}{}{}{}", &chunk[..lead], say, stop, marks))
}
