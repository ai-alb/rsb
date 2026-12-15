//! Over 500 lines on purpose: one lookup path (html `Lexicon`, 833-1117) that stays together, split only with its callers.
//! The sound of one word: the port of the html's `Lexicon` (misaki-en, html 833-1117). British only: the two dictionaries
//! (`gb_gold.json`, `gb_silver.json`), words made from them with `-s`, `-ed`, `-ing`, special words (the, to, in, a, I, ...) and numbers.
//! The sound `None` means the dictionaries do not know the word.

use std::collections::HashMap;

use crate::g2p::{self, Json};
use crate::numbers;
use crate::stress::{apply_stress, PRIMARY, SECONDARY};
use crate::tokens::{is_alpha, Token};

/// What the words around the current one tell (html `ctx`): does the next sound start with a vowel (`None`: a pause comes), and
/// is the next word `to`. `shout` and `after_article` are not in the html: see `Lexicon::lookup`.
#[derive(Clone, Copy)]
pub struct Ctx {
    pub future_vowel: Option<bool>,
    pub future_to: bool,
    /// The sentence has capitals only, so the capitals of a word tell nothing.
    pub shout: bool,
    /// The word before is `the`, `a` or `an`.
    pub after_article: bool,
    /// The word before is an ordinary word in capitals (`TELL US`): a shout in the middle of a sentence.
    pub after_caps: bool,
}

/// A dictionary entry: one sound, or one sound for each tag (`DEFAULT` for the rest, `None` before a pause). A tag with no sound
/// (JSON `null`) says the word is read letter by letter for that tag.
#[derive(Clone)]
enum Entry {
    One(String),
    Tags(HashMap<String, Option<String>>),
}

impl Entry {
    fn default(&self) -> Option<String> {
        match self {
            Entry::One(s) => Some(s.clone()),
            Entry::Tags(t) => t.get("DEFAULT").cloned().flatten(),
        }
    }

    /// Some tag has no sound: the word in capitals can be an acronym (`US`, `IT`).
    fn has_null(&self) -> bool {
        match self {
            Entry::One(_) => false,
            Entry::Tags(t) => t.values().any(Option::is_none),
        }
    }

    /// The sound for the tag (html `lookup`): the tag, else its parent tag, else `DEFAULT`.
    fn pick(&self, tag: Option<&str>, ctx: Option<Ctx>) -> Option<String> {
        let Entry::Tags(t) = self else { return self.default() };
        let key: Option<String> = if ctx.is_some_and(|c| c.future_vowel.is_none()) && t.contains_key("None") {
            Some("None".to_owned())
        } else if tag.is_some_and(|k| t.contains_key(k)) {
            tag.map(str::to_owned)
        } else {
            parent_tag(tag)
        };
        key.and_then(|k| t.get(&k)).or_else(|| t.get("DEFAULT")).cloned().flatten()
    }
}

/// The group of a tag: `VBD` is `VERB`, `NNS` is `NOUN`, `RB` is `ADV`, `JJ` is `ADJ` (html `parentTag`).
fn parent_tag(tag: Option<&str>) -> Option<String> {
    let t = tag?;
    Some(if t.starts_with("VB") {
        "VERB"
    } else if t.starts_with("NN") {
        "NOUN"
    } else if t.starts_with("ADV") || t.starts_with("RB") {
        "ADV"
    } else if t.starts_with("ADJ") || t.starts_with("JJ") {
        "ADJ"
    } else {
        t
    }
    .to_owned())
}

fn len(s: &str) -> usize {
    s.chars().count()
}

/// The word without its last `n` characters.
fn cut(s: &str, n: usize) -> &str {
    let end = s.char_indices().rev().nth(n.saturating_sub(1)).map_or(0, |(i, _)| i);
    &s[..end]
}

fn is_upper(s: &str) -> bool {
    s == s.to_uppercase()
}

/// First letter upper case, the rest lower case (html `capitalize`).
fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect(),
        None => String::new(),
    }
}

/// The word has only the letters of the dictionary: A-Z, a-z and the apostrophe and hyphen (html `allLexiconOrds`).
fn lexicon_letters(s: &str) -> bool {
    s.chars().all(|c| c.is_ascii_alphabetic() || c == '\'' || c == '-')
}

/// Words that stand for a name (html `SYMBOLS`).
fn symbol(word: &str) -> Option<&'static str> {
    match word {
        "%" => Some("percent"),
        "&" => Some("and"),
        "+" => Some("plus"),
        "@" => Some("at"),
        _ => None,
    }
}

/// A digit written another way (a superscript, a subscript) as the plain digit.
fn plain_digit(c: char) -> char {
    const SUPER: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹";
    const SUB: &str = "₀₁₂₃₄₅₆₇₈₉";
    for set in [SUPER, SUB] {
        if let Some(k) = set.chars().position(|x| x == c) {
            return char::from_digit(k as u32, 10).unwrap_or(c);
        }
    }
    c
}

/// An ending after digits: 1990s, 3rd, 5'd (html `isNumber`).
fn is_number(word: &str, head: bool) -> bool {
    if !word.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    let mut body = word;
    for end in ["ing", "'d", "ed", "'s", "st", "nd", "rd", "th", "s"] {
        if let Some(rest) = word.strip_suffix(end) {
            body = rest;
            break;
        }
    }
    body.chars().enumerate().all(|(i, c)| c.is_ascii_digit() || c == ',' || c == '.' || (head && i == 0 && c == '-'))
}

pub struct Lexicon {
    golds: HashMap<String, Entry>,
    silvers: HashMap<String, Entry>,
}

/// The words of a dictionary file, and the other way of writing each (`Paris` also as `paris`, `cat` also as `Cat`; html `grow`).
fn read_dictionary(text: &str, name: &str) -> Result<HashMap<String, Entry>, String> {
    let unreadable = || format!("{name} is not readable");
    let Json::Obj(map) = g2p::read(text) else { return Err(unreadable()) };
    let mut d: HashMap<String, Entry> = HashMap::new();
    for (word, value) in map {
        let entry = match value {
            Json::Str(s) => Entry::One(s),
            Json::Obj(tags) => {
                // `null` (read as `Other`) is kept: html `lookup` reads the letters for it.
                let t: HashMap<String, Option<String>> = tags
                    .into_iter()
                    .filter_map(|(k, v)| match v {
                        Json::Str(s) => Some((k, Some(s))),
                        Json::Other => Some((k, None)),
                        _ => None,
                    })
                    .collect();
                if t.is_empty() {
                    continue;
                }
                Entry::Tags(t)
            }
            _ => continue,
        };
        d.insert(word, entry);
    }
    let mut more: Vec<(String, Entry)> = Vec::new();
    for (k, v) in &d {
        if len(k) < 2 {
            continue;
        }
        if *k == k.to_lowercase() {
            let cap = capitalize(k);
            if *k != cap {
                more.push((cap, v.clone()));
            }
        } else if *k == capitalize(&k.to_lowercase()) {
            more.push((k.to_lowercase(), v.clone()));
        }
    }
    for (k, v) in more {
        d.entry(k).or_insert(v);
    }
    if d.is_empty() {
        return Err(unreadable());
    }
    Ok(d)
}

impl Lexicon {
    pub fn load(gold: &str, silver: &str) -> Result<Lexicon, String> {
        Ok(Lexicon { golds: read_dictionary(gold, "gb_gold.json")?, silvers: read_dictionary(silver, "gb_silver.json")? })
    }

    fn has(&self, word: &str) -> bool {
        self.golds.contains_key(word) || self.silvers.contains_key(word)
    }

    fn gold_default(&self, word: &str) -> Option<String> {
        self.golds.get(word).and_then(Entry::default)
    }

    /// The sound of letters said one by one, for `U.S.A.`, `FBI`: each letter's own sound, the last one stressed (html `getNNP`).
    fn get_nnp(&self, word: &str) -> Option<String> {
        let mut ps = String::new();
        for c in word.chars().filter(|c| c.is_alphabetic()) {
            let up: String = c.to_uppercase().collect();
            ps.push_str(&self.golds.get(&up)?.default()?);
        }
        let s = apply_stress(Some(ps), Some(0.0))?;
        Some(match s.rfind(SECONDARY) {
            Some(k) => format!("{}{}{}", &s[..k], PRIMARY, &s[k + SECONDARY.len_utf8()..]),
            None => s,
        })
    }

    /// Words with a sound of their own that depends on the words around them (html `getSpecialCase`).
    fn special(&self, word: &str, tag: &str, stress: Option<f32>, ctx: Ctx) -> Option<String> {
        if let Some(name) = symbol(word) {
            return self.lookup(name, None, None, Some(ctx));
        }
        if word.trim_matches('.').contains('.') && is_alpha(&word.replace('.', "")) && word.split('.').map(len).max().unwrap_or(0) < 3 {
            return self.get_nnp(word);
        }
        match word {
            "a" | "A" => return Some(if tag == "DT" { "ɐ" } else { "ˈA" }.to_owned()),
            "am" | "Am" | "AM" => {
                if tag.starts_with("NN") {
                    return self.get_nnp(word);
                }
                if ctx.future_vowel.is_none() || word != "am" || stress.is_some_and(|s| s > 0.0) {
                    return self.gold_default("am");
                }
                return Some("ɐm".to_owned());
            }
            "an" | "An" | "AN" => {
                if word == "AN" && tag.starts_with("NN") {
                    return self.get_nnp(word);
                }
                return Some("ɐn".to_owned());
            }
            _ => {}
        }
        if word == "I" && tag == "PRP" {
            return Some(format!("{SECONDARY}I"));
        }
        if matches!(word, "by" | "By" | "BY") && parent_tag(Some(tag)).as_deref() == Some("ADV") {
            return Some("bˈI".to_owned());
        }
        if word == "to" || word == "To" || (word == "TO" && (tag == "TO" || tag == "IN")) {
            return match ctx.future_vowel {
                None => self.gold_default("to"),
                Some(true) => Some("tʊ".to_owned()),
                Some(false) => Some("tə".to_owned()),
            };
        }
        if word == "in" || word == "In" || (word == "IN" && tag != "NNP") {
            let mark = if ctx.future_vowel.is_none() || tag != "IN" { PRIMARY.to_string() } else { String::new() };
            return Some(format!("{mark}ɪn"));
        }
        if word == "the" || word == "The" || (word == "THE" && tag == "DT") {
            return Some(if ctx.future_vowel == Some(true) { "ði" } else { "ðə" }.to_owned());
        }
        if tag == "IN" && matches!(word.to_lowercase().as_str(), "vs" | "vs.") {
            return self.lookup("versus", None, None, Some(ctx));
        }
        if matches!(word, "used" | "Used" | "USED") {
            if (tag == "VBD" || tag == "JJ") && ctx.future_to {
                return match self.golds.get("used") {
                    Some(Entry::Tags(t)) => t.get("VBD").cloned().flatten(),
                    _ => None,
                };
            }
            return self.gold_default("used");
        }
        None
    }

    /// The word is in a dictionary, or is a letter, or an acronym in capitals (html `isKnown`).
    fn is_known(&self, word: &str) -> bool {
        if self.has(word) || symbol(word).is_some() {
            return true;
        }
        if !is_alpha(word) || !lexicon_letters(word) {
            return false;
        }
        if len(word) == 1 {
            return true;
        }
        if is_upper(word) && self.has(&word.to_lowercase()) {
            return true;
        }
        let rest: String = word.chars().skip(1).collect();
        rest == rest.to_uppercase()
    }

    /// The sound of a word from the dictionaries (html `lookup`): gold, else silver, else letter by letter for a name in capitals.
    fn lookup(&self, word: &str, tag: Option<&str>, stress: Option<f32>, ctx: Option<Ctx>) -> Option<String> {
        let mut word = word.to_owned();
        let mut nnp: Option<bool> = None;
        if is_upper(&word) && !self.golds.contains_key(&word) {
            word = word.to_lowercase();
            nnp = Some(tag == Some("NNP"));
        }
        let entry = match self.golds.get(&word) {
            Some(e) => Some(e),
            None if nnp != Some(true) => self.silvers.get(&word),
            None => None,
        };
        // Not in the html: a word in capitals that has a `null` tag (`US`, `IT`) is an acronym, read as letters whatever the tag
        // says (the tagger is unsure about capitals). Two cases keep the word: a sentence of capitals only (a heading: `JOIN US`),
        // unless `the`, `a` or `an` comes before (`THE US ARMY`). Ctx `None` (a number word): the html way.
        let acronym = ctx.is_some() && is_upper(&word) && entry.is_some_and(Entry::has_null);
        let shout = ctx.is_some_and(|c| (c.shout && !c.after_article) || c.after_caps);
        let mut ps = match entry {
            Some(e) if acronym => {
                if shout {
                    e.default()
                } else {
                    None
                }
            }
            _ => entry.and_then(|e| e.pick(tag, ctx)),
        };
        if ps.is_none() || (nnp == Some(true) && !ps.as_ref().is_some_and(|p| p.contains(PRIMARY))) {
            if let Some(p) = self.get_nnp(&word) {
                return Some(p);
            }
            ps = None;
        }
        apply_stress(ps, stress)
    }

    /// The text is an ordinary word in capitals (`TELL`, `ARMY`), not an acronym: two letters or more, a dictionary has it, and no
    /// tag of it is read as letters.
    pub fn plain_caps(&self, text: &str) -> bool {
        if text.chars().count() < 2 || !text.chars().all(char::is_alphabetic) || !is_upper(text) {
            return false;
        }
        let word = text.to_lowercase();
        self.golds.get(&word).or_else(|| self.silvers.get(&word)).is_some_and(|e| !e.has_null())
    }

    /// The sound with `s` after it (html `_s`; British).
    pub fn add_s(stem: String) -> Option<String> {
        let c = stem.chars().last()?;
        Some(if "ptkfθ".contains(c) {
            stem + "s"
        } else if "szʃʒʧʤ".contains(c) {
            stem + "ɪz"
        } else {
            stem + "z"
        })
    }

    /// The sound with `ed` after it (html `_ed`; British).
    fn add_ed(stem: String) -> Option<String> {
        let c = stem.chars().last()?;
        Some(if "pkfθʃsʧ".contains(c) {
            stem + "t"
        } else if c == 'd' || c == 't' {
            stem + "ɪd"
        } else {
            stem + "d"
        })
    }

    /// The sound with `ing` after it (html `_ing`; British: not after `ə` or `ː`).
    fn add_ing(stem: String) -> Option<String> {
        let c = stem.chars().last()?;
        if c == 'ə' || c == 'ː' {
            return None;
        }
        Some(stem + "ɪŋ")
    }

    /// A word with `s`: `cats`, `boxes`, `flies`, `John's` (html `stemS`).
    pub fn stem_s(&self, word: &str, tag: Option<&str>, stress: Option<f32>, ctx: Option<Ctx>) -> Option<String> {
        if len(word) < 3 || !word.ends_with('s') {
            return None;
        }
        let stem = if !word.ends_with("ss") && self.is_known(cut(word, 1)) {
            cut(word, 1).to_owned()
        } else if (word.ends_with("'s") || (len(word) > 4 && word.ends_with("es") && !word.ends_with("ies"))) && self.is_known(cut(word, 2)) {
            cut(word, 2).to_owned()
        } else if len(word) > 4 && word.ends_with("ies") && self.is_known(&format!("{}y", cut(word, 3))) {
            format!("{}y", cut(word, 3))
        } else {
            return None;
        };
        Self::add_s(self.lookup(&stem, tag, stress, ctx)?)
    }

    /// A word with `ed`: `walked`, `liked` (html `stemEd`). Also `dipped` (doubled consonant) and `verified` (`ied`): the html has
    /// neither, so the sound of such a word came from the net before.
    fn stem_ed(&self, word: &str, tag: Option<&str>, stress: Option<f32>, ctx: Option<Ctx>) -> Option<String> {
        if len(word) < 4 || !word.ends_with('d') {
            return None;
        }
        let c: Vec<char> = word.chars().collect();
        let n = c.len();
        let plain = n > 4 && word.ends_with("ed") && !word.ends_with("eed");
        let stem: String = if !word.ends_with("dd") && self.is_known(cut(word, 1)) {
            cut(word, 1).to_owned()
        } else if plain && self.is_known(cut(word, 2)) {
            cut(word, 2).to_owned()
        } else if n > 4 && word.ends_with("ied") && self.is_known(&format!("{}y", cut(word, 3))) {
            format!("{}y", cut(word, 3))
        } else if plain && n > 5 && c[n - 3] == c[n - 4] && "bdgklmnprstvz".contains(c[n - 3]) && self.is_known(cut(word, 3)) {
            cut(word, 3).to_owned()
        } else {
            return None;
        };
        // A word that is not in the tagger's list has tag `XX`; one that ends in `ed` is a verb form (`lived` is `lˈɪvd`, not `lˈIvd`; R17).
        let tag = if tag == Some("XX") { Some("VBD") } else { tag };
        Self::add_ed(self.lookup(&stem, tag, stress, ctx)?)
    }

    /// A word with `ing`: `walking`, `making`, `running`, `picking` (html `stemIng`).
    fn stem_ing(&self, word: &str, tag: Option<&str>, stress: Option<f32>, ctx: Option<Ctx>) -> Option<String> {
        if len(word) < 5 || !word.ends_with("ing") {
            return None;
        }
        let c: Vec<char> = word.chars().collect();
        let n = c.len();
        // A doubled consonant before `ing` (`running`), or `cking` (`picking`).
        let doubled = n > 5 && ((c[n - 4] == c[n - 5] && "bcdgklmnprstvxz".contains(c[n - 4])) || word.ends_with("cking"));
        let stem = if len(word) > 5 && self.is_known(cut(word, 3)) {
            cut(word, 3).to_owned()
        } else if self.is_known(&format!("{}e", cut(word, 3))) {
            format!("{}e", cut(word, 3))
        } else if doubled && self.is_known(cut(word, 4)) {
            cut(word, 4).to_owned()
        } else {
            return None;
        };
        let tag = if tag == Some("XX") { Some("VBG") } else { tag };
        Self::add_ing(self.lookup(&stem, tag, stress, ctx)?)
    }

    /// The sound of a word: special words, dictionaries, endings (html `getWord`).
    fn get_word(&self, word: &str, tag: &str, stress: Option<f32>, ctx: Ctx) -> Option<String> {
        if let Some(ps) = self.special(word, tag, stress, ctx) {
            return Some(ps);
        }
        let mut word = word.to_owned();
        let lower = word.to_lowercase();
        let rest: String = word.chars().skip(1).collect();
        let (t, c) = (Some(tag), Some(ctx));
        if len(&word) > 1
            && is_alpha(&word.replace('\'', ""))
            && word != lower
            && (tag != "NNP" || len(&word) > 7)
            && !self.has(&word)
            && (is_upper(&word) || rest == rest.to_lowercase())
            && (self.has(&lower) || self.stem_s(&lower, t, stress, c).is_some() || self.stem_ed(&lower, t, stress, c).is_some() || self.stem_ing(&lower, t, stress, c).is_some())
        {
            word = lower;
        }
        if self.is_known(&word) {
            return self.lookup(&word, t, stress, c);
        }
        if word.ends_with("s'") && self.is_known(&format!("{}'s", cut(&word, 2))) {
            return self.lookup(&format!("{}'s", cut(&word, 2)), t, stress, c);
        }
        if word.ends_with('\'') && self.is_known(cut(&word, 1)) {
            return self.lookup(cut(&word, 1), t, stress, c);
        }
        self.stem_s(&word, t, stress, c)
            .or_else(|| self.stem_ed(&word, t, stress, c))
            .or_else(|| self.stem_ing(&word, t, Some(stress.unwrap_or(0.5)), c))
    }

    /// The money after an amount: "dollars" (html `appendCurrency`).
    fn append_currency(&self, ps: String, currency: Option<char>) -> String {
        let Some((note, _)) = currency.and_then(numbers::currency_units) else { return ps };
        match self.stem_s(&format!("{note}s"), None, None, None) {
            Some(unit) => format!("{ps} {unit}"),
            None => ps,
        }
    }

    /// A number as sounds, word after word, then its ending (html `getNumber`; the words come from `numbers.rs`).
    fn get_number(&self, word: &str, currency: Option<char>, head: bool) -> Option<String> {
        let found = numbers::get_number(word, currency, head)?;
        let said: Vec<String> = found
            .words
            .iter()
            .filter_map(|w| match w.as_str() {
                "dollars" | "pounds" | "euros" | "cents" => self.stem_s(w, None, None, None),
                "point" | "O" => self.lookup(w, None, Some(-2.0), None),
                _ => self.lookup(w, None, None, None),
            })
            .collect();
        if said.is_empty() {
            return None;
        }
        let ps = said.join(" ");
        match found.suffix.as_str() {
            "s" | "'s" => Self::add_s(ps),
            "ed" | "'d" => Self::add_ed(ps),
            "ing" => Self::add_ing(ps),
            _ => Some(ps),
        }
    }

    /// A dictionary answers the word (`pronscan.rs`), looked up as a plain noun on its own.
    pub fn knows(&self, word: &str) -> bool {
        let ctx = Ctx { future_vowel: None, future_to: false, shout: false, after_article: false, after_caps: false };
        self.call(&Token::new(word.to_owned(), "NN".to_owned(), false), ctx).is_some()
    }

    /// The sound of a token: its word, else a number (html `Lexicon.call`). `None`: no dictionary has it.
    pub fn call(&self, tk: &Token, ctx: Ctx) -> Option<String> {
        let word: String = tk.alias.as_deref().unwrap_or(&tk.text).chars().map(|c| if c == '‘' || c == '’' { '\'' } else { plain_digit(c) }).collect();
        let stress = if word == word.to_lowercase() { None } else if word == word.to_uppercase() { Some(2.0) } else { Some(0.5) };
        if let Some(ps) = self.get_word(&word, &tk.tag, stress, ctx) {
            return apply_stress(Some(self.append_currency(ps, tk.currency)), tk.stress);
        }
        if is_number(&word, tk.is_head) {
            return apply_stress(self.get_number(&word, tk.currency, tk.is_head), tk.stress);
        }
        None
    }
}
