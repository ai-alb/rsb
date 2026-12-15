//! Text to phonemes the way misaki does (html `MisakiEnglish`, `retokenize`, `mergeTokens`, `resolveTokens`, `tokenContext`,
//! 1150-1450): the text is cut into tokens (`tokens.rs`), each word gets its tag (`tagger.rs`) and its sound (`lexicon.rs`), a word
//! that no dictionary has goes to the model of `names.rs`.

use crate::lexicon::{Ctx, Lexicon};
use crate::names::Names;
use crate::stress::{apply_stress, is_consonant, is_vowel, weight, PRIMARY};
use crate::tagger::Tags;
use crate::tokens::{self, is_alpha, Token};

/// Marks that a sound string may hold (html `PUNCTS`), and the same without the quotes.
const PUNCTS: &str = ";:,.!?—…\"“”";
const NON_QUOTE: &str = ";:,.!?—…";
/// Marks that have no sound of their own inside a word (html `SUBTOKEN_JUNKS`).
const JUNKS: &str = "',-._‘’/";
/// Tags of marks (html `PUNCT_TAGS`).
const PUNCT_TAGS: [&str; 11] = [".", ",", "-LRB-", "-RRB-", "``", "\"\"", "''", ":", "$", "#", "NFP"];

pub struct Phonemizer {
    lexicon: Lexicon,
    tags: Tags,
}

/// A word of the text: one token, or tokens that stick together (`don't`, `10-12`, `well-known`).
enum Item {
    One(Token),
    Group(Vec<Token>),
}

/// The marks have their sound by their tag; `(` and `)` and quotes are kept as they are (html `PUNCT_TAG_PHONEMES`).
fn mark_sound(tag: &str) -> Option<&'static str> {
    match tag {
        "-LRB-" => Some("("),
        "-RRB-" => Some(")"),
        "``" => Some("“"),
        "\"\"" | "''" => Some("”"),
        _ => None,
    }
}

/// Tokens that came from one word, cut again into parts and joined with the ones that touch (html `retokenize`).
fn retokenize(tokens: Vec<Token>, own: &[String]) -> Vec<Item> {
    let mut words: Vec<Item> = Vec::new();
    let mut currency: Option<char> = None;
    let total = tokens.len();
    let next_tags: Vec<String> = tokens.iter().map(|t| t.tag.clone()).collect();
    for (i, tok) in tokens.into_iter().enumerate() {
        let mut tks: Vec<Token> = if tok.alias.is_none() && tok.phonemes.is_none() {
            tokens::subtokenize(&tok.text)
                .into_iter()
                .map(|t| {
                    let mut x = Token::new(t, tok.tag.clone(), false);
                    x.stress = tok.stress;
                    x
                })
                .collect()
        } else {
            vec![tok.clone()]
        };
        if let Some(last) = tks.last_mut() {
            last.ws = tok.ws;
        }
        let texts: Vec<String> = tks.iter().map(|t| t.text.clone()).collect();
        let count = tks.len();
        for (j, mut tk) in tks.drain(..).enumerate() {
            // The mark of a `/phonemes/` rule (`pron.rs`): its sound is given.
            if let Some(ps) = own_sound(&tk.text, own) {
                tk.phonemes = Some(ps.to_owned());
            }
            if tk.alias.is_some() || tk.phonemes.is_some() {
                // already resolved
            } else if tk.tag == "$" && matches!(tk.text.as_str(), "$" | "£" | "€") {
                currency = tk.text.chars().next();
                tk.phonemes = Some(String::new());
            } else if tk.tag == ":" && (tk.text == "-" || tk.text == "–") {
                tk.phonemes = Some("—".to_owned());
            } else if PUNCT_TAGS.contains(&tk.tag.as_str()) && !tk.text.chars().all(|c| c.to_lowercase().next().is_some_and(|l| l.is_ascii_lowercase())) {
                tk.phonemes = Some(match mark_sound(&tk.tag) {
                    Some(s) => s.to_owned(),
                    None => tk.text.chars().filter(|c| PUNCTS.contains(*c)).collect(),
                });
            } else if currency.is_some() {
                if tk.tag != "CD" {
                    currency = None;
                } else if j + 1 == count && (i + 1 == total || next_tags[i + 1] != "CD") {
                    tk.currency = currency;
                }
            } else if j > 0 && j + 1 < count && tk.text == "2" {
                let before = texts[j - 1].chars().last();
                let after = texts[j + 1].chars().next();
                if let (Some(b), Some(a)) = (before, after) {
                    if is_alpha(&format!("{b}{a}")) {
                        tk.alias = Some("to".to_owned());
                    }
                }
            }
            if tk.alias.is_some() || tk.phonemes.is_some() {
                words.push(Item::One(tk));
                continue;
            }
            if let Some(Item::Group(g)) = words.last_mut() {
                if g.last().is_some_and(|t| !t.ws) {
                    tk.is_head = false;
                    g.push(tk);
                    continue;
                }
            }
            if tk.ws {
                words.push(Item::One(tk));
            } else {
                words.push(Item::Group(vec![tk]));
            }
        }
    }
    words
        .into_iter()
        .map(|w| match w {
            Item::Group(mut g) if g.len() == 1 => Item::One(g.remove(0)),
            other => other,
        })
        .collect()
}

/// The sound that `text` stands for when it is the mark of a rule.
fn own_sound<'a>(text: &str, own: &'a [String]) -> Option<&'a str> {
    let mut chars = text.chars();
    let n = crate::pron::mark(chars.next()?)?;
    if chars.next().is_some() {
        return None;
    }
    own.get(n).map(String::as_str)
}

/// Tokens of one word as one token (html `mergeTokens`). `unk`: the sound of a part that has none yet; with it the sounds of the
/// parts are joined, and `None` leaves the sound open.
fn merge(tokens: &[Token], unk: Option<&str>) -> Token {
    let mut stresses: Vec<f32> = Vec::new();
    for s in tokens.iter().filter_map(|t| t.stress) {
        if !stresses.contains(&s) {
            stresses.push(s);
        }
    }
    let currency = tokens.iter().filter_map(|t| t.currency).max();
    let phonemes = unk.map(|unk| {
        let mut ps = String::new();
        for t in tokens {
            if t.prespace && !ps.is_empty() && !ps.ends_with(char::is_whitespace) && t.phonemes.as_deref().is_some_and(|p| !p.is_empty()) {
                ps.push(' ');
            }
            ps.push_str(t.phonemes.as_deref().unwrap_or(unk));
        }
        ps
    });
    let weight_of = |t: &Token| t.text.chars().map(|c| if c.to_lowercase().next() == Some(c) { 1 } else { 2 }).sum::<usize>();
    let mut best = &tokens[0];
    for t in tokens {
        if weight_of(t) > weight_of(best) {
            best = t;
        }
    }
    let mut text = String::new();
    for (k, t) in tokens.iter().enumerate() {
        text.push_str(&t.text);
        if k + 1 < tokens.len() && t.ws {
            text.push(' ');
        }
    }
    let last = &tokens[tokens.len() - 1];
    let mut out = Token::new(text, best.tag.clone(), last.ws);
    out.phonemes = phonemes;
    out.is_head = tokens[0].is_head;
    out.stress = if stresses.len() == 1 { Some(stresses[0]) } else { None };
    out.currency = currency;
    out.prespace = tokens[0].prespace;
    out
}

/// What the sound just found tells about the next word to the left (html `tokenContext`).
fn context(ctx: Ctx, ps: Option<&str>, tok: &Token) -> Ctx {
    let mut vowel = ctx.future_vowel;
    for c in ps.unwrap_or("").chars() {
        if is_vowel(c) || is_consonant(c) || NON_QUOTE.contains(c) {
            vowel = if NON_QUOTE.contains(c) { None } else { Some(is_vowel(c)) };
            break;
        }
    }
    let future_to = tok.text == "to" || tok.text == "To" || (tok.text == "TO" && (tok.tag == "TO" || tok.tag == "IN"));
    Ctx { future_vowel: vowel, future_to, shout: ctx.shout, after_article: false, after_caps: false }
}

/// The sentence has capital letters only, three at least: a heading or a shout, where capitals tell nothing about a word.
fn loud(text: &str) -> bool {
    let mut capitals = 0;
    for c in text.chars().filter(|c| c.is_alphabetic()) {
        if c.is_lowercase() {
            return false;
        }
        if c.is_uppercase() {
            capitals += 1;
        }
    }
    capitals >= 3
}

/// The word before item `at` is `the`, `a` or `an`.
fn after_article(items: &[Item], at: usize) -> bool {
    let Some(Item::One(t)) = at.checked_sub(1).and_then(|k| items.get(k)) else { return false };
    ["the", "a", "an"].iter().any(|w| t.text.eq_ignore_ascii_case(w))
}

/// Sounds for the parts of a word that have none, and the stress of a word of several parts (html `resolveTokens`).
fn resolve(tokens: &mut [Token]) {
    let mut text = String::new();
    for (k, t) in tokens.iter().enumerate() {
        text.push_str(&t.text);
        if k + 1 < tokens.len() && t.ws {
            text.push(' ');
        }
    }
    let mut kinds = [false; 3];
    for c in text.chars().filter(|c| !JUNKS.contains(*c)) {
        kinds[if c.is_alphabetic() { 0 } else if c.is_ascii_digit() { 1 } else { 2 }] = true;
    }
    let prespace = text.contains(' ') || text.contains('/') || kinds.iter().filter(|k| **k).count() > 1;
    let last = tokens.len() - 1;
    for (i, tk) in tokens.iter_mut().enumerate() {
        if tk.phonemes.is_none() {
            if i == last && tk.text.chars().count() == 1 && NON_QUOTE.contains(tk.text.as_str()) {
                tk.phonemes = Some(tk.text.clone());
            } else if tk.text.chars().all(|c| JUNKS.contains(c)) {
                tk.phonemes = Some(String::new());
            }
        } else if i > 0 {
            tk.prespace = prespace;
        }
    }
    if prespace {
        return;
    }
    // (has a primary stress, weight, place) of the parts that have a sound.
    let mut parts: Vec<(usize, usize, usize)> = tokens
        .iter()
        .enumerate()
        .filter_map(|(i, t)| t.phonemes.as_deref().filter(|p| !p.is_empty()).map(|p| (usize::from(p.contains(PRIMARY)), weight(p), i)))
        .collect();
    if parts.len() == 2 && tokens[parts[0].2].text.chars().count() == 1 {
        let i = parts[1].2;
        tokens[i].phonemes = apply_stress(tokens[i].phonemes.take(), Some(-0.5));
        return;
    }
    if parts.len() < 2 || parts.iter().map(|p| p.0).sum::<usize>() <= (parts.len() + 1) / 2 {
        return;
    }
    parts.sort();
    for &(_, _, i) in parts.iter().take(parts.len() / 2) {
        tokens[i].phonemes = apply_stress(tokens[i].phonemes.take(), Some(-0.5));
    }
}

/// Joined letters and full-width letters and digits as plain ones, the part of NFKC that books have (html `normalize`).
fn plain_letters(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{FB00}' => out.push_str("ff"),
            '\u{FB01}' => out.push_str("fi"),
            '\u{FB02}' => out.push_str("fl"),
            '\u{FB03}' => out.push_str("ffi"),
            '\u{FB04}' => out.push_str("ffl"),
            '\u{FB05}' | '\u{FB06}' => out.push_str("st"),
            '\u{FF10}'..='\u{FF19}' | '\u{FF21}'..='\u{FF3A}' | '\u{FF41}'..='\u{FF5A}' => {
                out.push(char::from_u32(c as u32 - 0xFEE0).unwrap_or(c));
            }
            _ => out.push(c),
        }
    }
    out
}

/// The text cut at the digits: `3rd` is `3` and `rd`.
fn digit_runs(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut prev: Option<bool> = None;
    for (i, c) in s.char_indices() {
        let d = c.is_ascii_digit();
        if prev.is_some_and(|p| p != d) {
            out.push(&s[start..i]);
            start = i;
        }
        prev = Some(d);
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

impl Phonemizer {
    pub fn load(gold: &str, silver: &str, tags: &str) -> Result<Phonemizer, String> {
        Ok(Phonemizer { lexicon: Lexicon::load(gold, silver)?, tags: Tags::load(tags)? })
    }

    /// A dictionary answers the word (`Lexicon::knows`).
    pub fn knows(&self, word: &str) -> bool {
        self.lexicon.knows(&plain_letters(word))
    }

    /// The tokens of the text with their tags: the rule tag, or the perceptron's for a word it knows (html `tokenize` of the class).
    /// `fold`: the sentence is in capitals only. Not in the html: the tags are guessed from the words in lower case (a word of more
    /// than one letter), else every such word is a name (`ARRIVED` read letter by letter). The tokens keep their own letters.
    fn tag(&self, text: &str, fold: bool) -> Vec<Token> {
        let toks = tokens::tokenize(text);
        let folded: Vec<(String, bool)>;
        let seen: &[(String, bool)] = if fold {
            folded = toks.iter().map(|t| (if t.0.chars().count() > 1 { t.0.to_lowercase() } else { t.0.clone() }, t.1)).collect();
            &folded
        } else {
            &toks
        };
        let words: Vec<String> = seen.iter().map(|t| t.0.clone()).collect();
        let mut quotes = [0usize; 2];
        let mut out = Vec::with_capacity(toks.len());
        for i in 0..toks.len() {
            // The rule runs for every token: it counts the quotes.
            let rule = tokens::rule_tag(seen, i, &mut quotes);
            let tag = if self.tags.knows(&seen[i].0.to_lowercase()) { self.tags.tag_of(&words, i) } else { rule.to_owned() };
            out.push(Token::new(toks[i].0.clone(), tag, toks[i].1));
        }
        out
    }

    /// The word before item `at` is an ordinary word in capitals: `TELL` before `US` in `he shouted TELL US now`.
    fn after_caps(&self, items: &[Item], at: usize) -> bool {
        let Some(Item::One(t)) = at.checked_sub(1).and_then(|k| items.get(k)) else { return false };
        self.lexicon.plain_caps(&t.text)
    }

    /// One sentence as phonemes, with a space where the text has one (html `MisakiEnglish.phonemize`). `names`: the model for the
    /// words no dictionary has; without it they stay silent. `own`: the sounds of the marks in `text` (`pron.rs`).
    pub fn phonemize(&self, text: &str, own: &[String], mut names: Option<&mut Names>) -> String {
        let text = plain_letters(text);
        let shout = loud(&text);
        let mut items = retokenize(self.tag(text.trim_start(), shout), own);
        let mut ctx = Ctx { future_vowel: None, future_to: false, shout, after_article: false, after_caps: false };
        for at in (0..items.len()).rev() {
            let article = after_article(&items, at);
            let caps = !article && self.after_caps(&items, at);
            match &mut items[at] {
                Item::One(w) => {
                    if w.phonemes.is_none() {
                        w.phonemes = self.lexicon.call(w, Ctx { after_article: article, after_caps: caps, ..ctx });
                    }
                    if w.phonemes.is_none() && !w.text.chars().any(char::is_alphanumeric) {
                        // Marks only that no dictionary has (`「`): the model has no word to guess, so the ones it knows or silence.
                        w.phonemes = Some(w.text.chars().filter(|c| PUNCTS.contains(*c)).collect());
                    }
                    if w.phonemes.is_none() {
                        if let Some(n) = names.as_deref_mut() {
                            w.phonemes = Some(self.fallback(&w.text, n));
                        }
                    }
                    ctx = context(ctx, w.phonemes.as_deref(), w);
                }
                Item::Group(w) => {
                    let (mut left, mut right) = (0, w.len());
                    let mut missing = false;
                    while left < right {
                        let span = &w[left..right];
                        let tk = if span.iter().any(|t| t.alias.is_some() || t.phonemes.is_some()) { None } else { Some(merge(span, None)) };
                        let found = tk.as_ref().and_then(|tk| self.lexicon.call(tk, Ctx { after_article: article, after_caps: caps, ..ctx }).map(|ps| (tk.clone(), ps)));
                        if let Some((tk, ps)) = found {
                            ctx = context(ctx, Some(&ps), &tk);
                            w[left].phonemes = Some(ps);
                            for x in &mut w[left + 1..right] {
                                x.phonemes = Some(String::new());
                            }
                            right = left;
                            left = 0;
                        } else if left + 1 < right {
                            left += 1;
                        } else {
                            right -= 1;
                            let t = &mut w[right];
                            if t.phonemes.is_none() {
                                if t.text.chars().all(|c| JUNKS.contains(c)) {
                                    t.phonemes = Some(String::new());
                                } else if !t.text.chars().any(char::is_alphanumeric) {
                                    // Marks only (`「`, `…` on a word): not a reason to send the whole word to the model.
                                    t.phonemes = Some(t.text.chars().filter(|c| PUNCTS.contains(*c)).collect());
                                } else if names.is_some() {
                                    missing = true;
                                    break;
                                }
                            }
                            left = 0;
                        }
                    }
                    if missing {
                        let whole = merge(w, None);
                        if let Some(n) = names.as_deref_mut() {
                            w[0].phonemes = Some(self.fallback(&whole.text, n));
                        }
                        for x in &mut w[1..] {
                            x.phonemes = Some(String::new());
                        }
                    } else {
                        resolve(w);
                    }
                }
            }
        }
        let mut out = String::new();
        for item in items {
            let t = match item {
                Item::One(t) => t,
                Item::Group(g) => merge(&g, Some("")),
            };
            out.push_str(&t.phonemes.unwrap_or_default().replace('ɾ', "T").replace('ʔ', "t"));
            if t.ws {
                out.push(' ');
            }
        }
        out
    }

    /// A word no dictionary has: the model reads each part, digits are read as numbers (html `englishFallback`).
    fn fallback(&self, text: &str, names: &mut Names) -> String {
        let mut out: Vec<String> = Vec::new();
        for piece in text.split_whitespace() {
            let core = piece.trim_matches(|c: char| !c.is_alphanumeric());
            if core.is_empty() {
                continue;
            }
            let start = piece.find(core).unwrap_or(0);
            let mut said: Vec<String> = Vec::new();
            for part in digit_runs(core) {
                if part.starts_with(|c: char| c.is_ascii_digit()) {
                    said.push(self.phonemize(part, &[], None));
                } else {
                    let part = part.trim_matches(|c: char| "-.,/:'".contains(c));
                    if part.chars().any(char::is_alphanumeric) {
                        said.push(names.say(part).unwrap_or_default());
                    }
                }
            }
            out.push(format!("{}{}{}", &piece[..start], said.join(" "), &piece[start + core.len()..]));
        }
        out.join(" ")
    }
}
