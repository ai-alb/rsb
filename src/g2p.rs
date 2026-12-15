//! The small JSON reader of the voice files, and the model's input: the phonemes of a sentence (`phonemize.rs`) as ids.

use std::collections::HashMap;
use std::iter::Peekable;
use std::str::Chars;

use crate::names::Names;
use crate::numbers;
use crate::phonemize::Phonemizer;

/// Phoneme ids of one call, without the two pads: the model's own limit (512 ids with pads, 511 fails).
pub const MOST: usize = 510;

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

/// The phonemes of `text` that the model knows, each with its id. `names`: the model for the words that no dictionary has.
pub fn sounds(text: &str, phonemizer: &Phonemizer, vocab: &HashMap<String, Json>, names: &mut Names) -> Vec<(char, i64)> {
    let id = |ch: char| match vocab.get(ch.to_string().as_str()) {
        Some(Json::Num(n)) => Some(*n as i64),
        _ => None,
    };
    let (text, own) = crate::pron::apply(text, |c| id(c).is_some());
    let text = numbers::fix_times(&crate::years::comma_after_intro(&crate::years::fix_years(&numbers::fix_groups(&numbers::fix_ranges(&crate::abbr::fix(&text))))));
    // One sentence at a time, as the html does: a line in capitals among other sentences is still a line in capitals.
    let mut said = String::new();
    for part in crate::chunks::cut(&text) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let ps = phonemizer.phonemize(part, &own, Some(&mut *names));
        if !said.is_empty() && !ps.is_empty() {
            said.push(' ');
        }
        said.push_str(&ps);
    }
    said.chars().filter_map(|c| id(c).map(|i| (c, i))).collect()
}

/// The model's input: the ids with the 0 pad at both ends, cut at a space when they are more than `MOST`.
pub fn pack(known: &[(char, i64)]) -> Vec<i64> {
    let mut keep = known.len();
    if keep > MOST {
        keep = MOST;
        // Whole words: back to the last space, unless a space follows the kept ids.
        if known[keep].0 != ' ' {
            if let Some(at) = known[..keep].iter().rposition(|(c, _)| *c == ' ') {
                keep = at;
            }
        }
    }
    let mut out = vec![0];
    out.extend(known[..keep].iter().map(|(_, i)| *i));
    out.push(0);
    out
}
