//! Text to phoneme ids, the port of the html's `misaki-en`: British dictionaries, the `-s`, `-ed`, `-ing` endings and, for words
//! the dictionaries lack, the model of `names.rs`. Not yet: tags, stress rules, numbers. Digits are left out.

use std::collections::HashMap;
use std::iter::Peekable;
use std::str::Chars;

use crate::names::Names;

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

/// The sound of a word: from the dictionary, else from its stem and ending.
fn sound(words: &HashMap<String, String>, word: &str) -> Option<String> {
    if let Some(s) = find(words, word) {
        return Some(s);
    }
    for ending in ["'s", "s", "ed", "d", "ing"] {
        let Some(stem) = word.strip_suffix(ending) else { continue };
        let Some(mut s) = find(words, stem) else { continue };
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
        return Some(s);
    }
    None
}

/// The model's input for the start of `text`: whole words while they fit, with the 0 pad at both ends. `names`: the words of the
/// text that neither dictionary has.
pub fn ids(text: &str, words: &HashMap<String, String>, vocab: &HashMap<String, Json>, names: &mut Names) -> Vec<i64> {
    let id = |ch: char| match vocab.get(ch.to_string().as_str()) {
        Some(Json::Num(n)) => Some(*n as i64),
        _ => None,
    };
    let mut out = vec![0];
    let mut word = String::new();
    // The space added at the end closes the last word.
    for ch in text.chars().chain([' ']) {
        let ch = if ch == '’' { '\'' } else { ch };
        if ch.is_alphabetic() || (ch == '\'' && !word.is_empty()) {
            word.push(ch);
            continue;
        }
        if !word.is_empty() {
            let whole = word.trim_end_matches('\'');
            // A word the dictionaries lack (a name) is read letter by letter by the model.
            let said = sound(words, whole).or_else(|| names.say(whole)).unwrap_or_default().replace('ɾ', "T").replace('ʔ', "t");
            let new: Vec<i64> = said.chars().filter_map(id).collect();
            if out.len() + new.len() > MOST {
                break;
            }
            out.extend(new);
            word.clear();
        }
        if out.len() >= MOST {
            break;
        }
        out.extend(id(if ch.is_whitespace() { ' ' } else { ch }));
    }
    out.push(0);
    out
}
