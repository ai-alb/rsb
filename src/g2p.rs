//! Text to phoneme ids, the port of the html's `misaki-en`: British dictionaries, the `-s`, `-ed`, `-ing` endings and, for words
//! the dictionaries lack, the model of `names.rs`; numbers and money are read as words (`numbers.rs`). Not yet: tags, stress rules.

use std::collections::HashMap;
use std::iter::Peekable;
use std::str::Chars;

use crate::names::Names;
use crate::numbers;

/// Phoneme ids of one call, without the two pads.
const MOST: usize = 400;

/// The parts of JSON that the voice files use.
pub enum Json {
    Str(String),
    Num(f64),
    Arr(Vec<Json>),
    Obj(HashMap<String, Json>),
    Other,
}

/// Reads a whole file.
pub fn read(text: &str) -> Json {
    parse(&mut text.chars().peekable(), 0)
}

/// Reads one value. Bad input gives `Other` or a short object or list, never a panic.
pub fn parse(c: &mut Peekable<Chars>, depth: u8) -> Json {
    skip(c);
    match c.next() {
        Some('"') => Json::Str(string(c)),
        Some('{') if depth < 8 => {
            let mut map = HashMap::new();
            loop {
                skip(c);
                match c.peek() {
                    None => break,
                    Some('}') => {
                        c.next();
                        break;
                    }
                    Some(_) => {}
                }
                let key = parse(c, depth + 1);
                skip(c);
                if c.next_if_eq(&':').is_some() {
                    let value = parse(c, depth + 1);
                    if let Json::Str(key) = key {
                        map.insert(key, value);
                    }
                }
            }
            Json::Obj(map)
        }
        Some('[') if depth < 8 => {
            let mut list = Vec::new();
            loop {
                skip(c);
                match c.peek() {
                    None => break,
                    Some(']') => {
                        c.next();
                        break;
                    }
                    Some(_) => {}
                }
                list.push(parse(c, depth + 1));
            }
            Json::Arr(list)
        }
        Some(first) => {
            let mut word = first.to_string();
            while let Some(x) = c.next_if(|x| !matches!(x, ',' | '}' | ']' | ':') && !x.is_whitespace()) {
                word.push(x);
            }
            word.parse().map_or(Json::Other, Json::Num)
        }
        None => Json::Other,
    }
}

fn skip(c: &mut Peekable<Chars>) {
    while c.next_if(|x| x.is_whitespace() || *x == ',').is_some() {}
}

/// The rest of a string, after its opening quote.
fn string(c: &mut Peekable<Chars>) -> String {
    let mut s = String::new();
    while let Some(x) = c.next() {
        match x {
            '"' => break,
            '\\' => match c.next() {
                Some('u') => {
                    let hex: String = c.by_ref().take(4).collect();
                    s.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                }
                Some(other) => s.push(other),
                None => break,
            },
            _ => s.push(x),
        }
    }
    s
}

/// Adds the words of a dictionary file; a word already there stays. Of a word with several sounds the default is taken.
pub fn add_words(words: &mut HashMap<String, String>, text: &str) {
    let Json::Obj(map) = read(text) else { return };
    for (word, value) in map {
        let sound = match value {
            Json::Str(s) => Some(s),
            Json::Obj(mut tags) => match tags.remove("DEFAULT") {
                Some(Json::Str(s)) => Some(s),
                _ => None,
            },
            _ => None,
        };
        if let Some(sound) = sound {
            words.entry(word).or_insert(sound);
        }
    }
}

fn find(words: &HashMap<String, String>, word: &str) -> Option<String> {
    if let Some(s) = words.get(word) {
        return Some(s.clone());
    }
    let lower = word.to_lowercase();
    if let Some(s) = words.get(&lower) {
        return Some(s.clone());
    }
    let mut rest = lower.chars();
    let capital: String = rest.next().into_iter().flat_map(char::to_uppercase).chain(rest).collect();
    words.get(&capital).cloned()
}

/// A word with an ending: `s` (also `'s`), `ed` (also `d`) or `ing` added to its sound.
fn with_ending(mut s: String, ending: &str) -> String {
    let last = s.chars().last().unwrap_or(' ');
    s.push_str(match ending {
        "ing" => "ɪŋ",
        "ed" | "d" if "td".contains(last) => "ɪd",
        "ed" | "d" if "pkfθʃsʧ".contains(last) => "t",
        "ed" | "d" => "d",
        _ if "szʃʒʧʤ".contains(last) => "ɪz",
        _ if "ptkfθ".contains(last) => "s",
        _ => "z",
    });
    s
}

/// The sound of a word: from the dictionary, else from its stem and ending.
fn sound(words: &HashMap<String, String>, word: &str) -> Option<String> {
    if let Some(s) = find(words, word) {
        return Some(s);
    }
    for ending in ["'s", "s", "ed", "d", "ing"] {
        let Some(stem) = word.strip_suffix(ending) else { continue };
        let Some(s) = find(words, stem) else { continue };
        return Some(with_ending(s, ending));
    }
    None
}

/// A piece of the text: a word, a number or one mark (space, comma, ...).
enum Piece {
    Word { text: String, currency: Option<char> },
    Number { text: String, head: bool, currency: Option<char> },
    Mark(char),
}

/// Words that count a number: "$5 million" is five million dollars (html `retokenize`: the money goes to the last of them).
const SCALES: [&str; 5] = ["hundred", "thousand", "million", "billion", "trillion"];
/// Letters after a number that it keeps (html `Lexicon.isNumber`): 1990s, 3rd, 5'd.
const ENDINGS: [&str; 9] = ["ing", "'d", "ed", "'s", "st", "nd", "rd", "th", "s"];
/// Marks that sit before a word, so that what follows them starts a word (html `PREFIX`).
const PREFIX: &str = "([{\"'“‘`$£€¥#«¿¡*&<§=+_";

/// The text cut into words, numbers and marks. A `$`, `£` or `€` is not a piece: the amount after it takes it.
fn pieces(text: &str) -> Vec<Piece> {
    let c: Vec<char> = text.chars().map(|x| if x == '’' { '\'' } else { x }).chain([' ']).collect();
    let mut out: Vec<Piece> = Vec::new();
    let mut currency: Option<char> = None;
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        let head = i == 0 || c[i - 1].is_whitespace() || PREFIX.contains(c[i - 1]);
        if ch.is_alphabetic() {
            let mut j = i + 1;
            while j < c.len() && (c[j].is_alphabetic() || c[j] == '\'') {
                j += 1;
            }
            let text: String = c[i..j].iter().collect();
            let after_number = matches!(out.iter().rev().find(|p| !matches!(p, Piece::Mark(m) if m.is_whitespace())), Some(Piece::Number { .. }));
            // The money goes to the last number word, or else it is dropped by the next word.
            let money = if after_number && SCALES.contains(&text.to_lowercase().as_str()) { currency.take() } else { currency = None; None };
            out.push(Piece::Word { text, currency: money });
            i = j;
        } else if ch.is_ascii_digit() || (ch == '-' && head && c.get(i + 1).is_some_and(|x| x.is_ascii_digit())) {
            let mut j = i + 1;
            while j < c.len() && (c[j].is_ascii_digit() || (matches!(c[j], ',' | '.') && c.get(j + 1).is_some_and(|x| x.is_ascii_digit()))) {
                j += 1;
            }
            let mut end = j;
            while end < c.len() && (c[end].is_ascii_alphabetic() || c[end] == '\'') {
                end += 1;
            }
            let tail: String = c[j..end].iter().collect();
            if !ENDINGS.contains(&tail.as_str()) {
                end = j;
            }
            let text: String = c[i..end].iter().collect();
            // A number that is followed by another number word leaves the money to that one.
            let mut next = end;
            while next < c.len() && c[next].is_whitespace() {
                next += 1;
            }
            let stop = (next..c.len()).find(|&m| !c[m].is_alphabetic()).unwrap_or(c.len());
            let following: String = c[next..stop].iter().collect::<String>().to_lowercase();
            let more = SCALES.contains(&following.as_str()) || c.get(next).is_some_and(|x| x.is_ascii_digit());
            let money = if more { None } else { currency.take() };
            out.push(Piece::Number { text, head, currency: money });
            i = end;
        } else if matches!(ch, '$' | '£' | '€') {
            currency = Some(ch);
            i += 1;
        } else {
            out.push(Piece::Mark(if ch.is_whitespace() { ' ' } else { ch }));
            i += 1;
        }
    }
    out
}

/// The sound of a number token: its words one after the other, then its ending.
fn number(words: &HashMap<String, String>, text: &str, head: bool, currency: Option<char>) -> String {
    let Some(found) = numbers::get_number(text, currency, head) else { return String::new() };
    let said = found.words.iter().filter_map(|w| sound(words, w)).collect::<Vec<_>>().join(" ");
    match found.suffix.as_str() {
        "s" | "'s" | "ed" | "'d" | "ing" => with_ending(said, found.suffix.trim_start_matches('\'')),
        _ => said,
    }
}

/// A word that ends an amount ("million") says the money after it: "dollars" (html `appendCurrency`).
fn money(words: &HashMap<String, String>, said: String, currency: char) -> String {
    let Some((note, _)) = numbers::currency_units(currency) else { return said };
    match sound(words, &format!("{note}s")) {
        Some(unit) => format!("{said} {unit}"),
        None => said,
    }
}

/// The model's input for the start of `text`: whole words while they fit, with the 0 pad at both ends. `names`: the words of the
/// text that neither dictionary has.
pub fn ids(text: &str, words: &HashMap<String, String>, vocab: &HashMap<String, Json>, names: &mut Names) -> Vec<i64> {
    let id = |ch: char| match vocab.get(ch.to_string().as_str()) {
        Some(Json::Num(n)) => Some(*n as i64),
        _ => None,
    };
    let mut out = vec![0];
    for piece in pieces(&numbers::fix_times(text)) {
        let said = match piece {
            Piece::Mark('%') => sound(words, "percent").unwrap_or_default(),
            Piece::Mark(ch) => ch.to_string(),
            Piece::Word { text, currency } => {
                let whole = text.trim_end_matches('\'');
                // A word the dictionaries lack (a name) is read letter by letter by the model.
                let said = sound(words, whole).or_else(|| names.say(whole)).unwrap_or_default();
                match currency {
                    Some(c) => money(words, said, c),
                    None => said,
                }
            }
            Piece::Number { text, head, currency } => number(words, &text, head, currency),
        };
        let new: Vec<i64> = said.replace('ɾ', "T").replace('ʔ', "t").chars().filter_map(id).collect();
        if out.len() + new.len() > MOST {
            break;
        }
        out.extend(new);
    }
    out.push(0);
    out
}
