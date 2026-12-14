//! The text cut into tokens and tagged with rules, in place of spaCy (html `tokenize`, `splitChunk`, `ruleTag`, `subtokenize`, 1151-1250).
//! A token is a word, a number or one mark; `phonemize.rs` puts them together again and finds their sounds.

/// A piece of the text on its way to its sounds (html `token`).
#[derive(Clone)]
pub struct Token {
    pub text: String,
    /// spaCy's name for the kind of word: `NNP` name, `DT` article, `CD` number, `.` full stop, ...
    pub tag: String,
    /// A space follows in the text.
    pub ws: bool,
    pub phonemes: Option<String>,
    /// The first part of a word (`12` in `10-12` is not).
    pub is_head: bool,
    /// Said as this word instead of its text (`2` in `a2z` is `to`).
    pub alias: Option<String>,
    pub stress: Option<f32>,
    pub currency: Option<char>,
    pub prespace: bool,
}

impl Token {
    pub fn new(text: String, tag: String, ws: bool) -> Token {
        Token { text, tag, ws, phonemes: None, is_head: true, alias: None, stress: None, currency: None, prespace: false }
    }
}

const ABBREV: [&str; 150] = [
    "._.", "10a.m.", "10p.m.", "11a.m.", "11p.m.", "12a.m.", "12p.m.", "1a.m.", "1p.m.", "2a.m.", "2p.m.", "3a.m.", "3p.m.",
    "4a.m.", "4p.m.", "5a.m.", "5p.m.", "6a.m.", "6p.m.", "7a.m.", "7p.m.", "8a.m.", "8p.m.", "9a.m.", "9p.m.", "Adm.",
    "Ak.", "Ala.", "Apr.", "Ariz.", "Ark.", "Aug.", "Bros.", "Calif.", "Co.", "Colo.", "Conn.", "Corp.", "D.C.", "Dec.",
    "Del.", "Dr.", "E.G.", "E.g.", "Feb.", "Fla.", "Ga.", "Gen.", "Gov.", "I.E.", "I.e.", "Ia.", "Id.", "Ill.", "Inc.",
    "Ind.", "Jan.", "Jr.", "Jul.", "Jun.", "Kan.", "Kans.", "Ky.", "La.", "Ltd.", "Mar.", "Mass.", "Md.", "Messrs.",
    "Mich.", "Minn.", "Miss.", "Mo.", "Mont.", "Mr.", "Mrs.", "Ms.", "Mt.", "N.C.", "N.D.", "N.H.", "N.J.", "N.M.", "N.Y.",
    "Neb.", "Nebr.", "Nev.", "Nov.", "Oct.", "Okla.", "Ore.", "Pa.", "Ph.D.", "Prof.", "Rep.", "Rev.", "S.C.", "Sen.",
    "Sep.", "Sept.", "St.", "Tenn.", "Va.", "Wash.", "Wis.", "a.", "a.m.", "b.", "c.", "co.", "d.", "e.", "e.g.", "f.",
    "g.", "h.", "i.", "i.e.", "j.", "k.", "l.", "m.", "n.", "o.", "p.", "p.m.", "q.", "r.", "s.", "t.", "u.", "v.", "v.s.",
    "vs.", "w.", "x.", "y.", "z.", "°C.", "°F.", "°K.", "°c.", "°f.", "°k.", "ä.", "ö.", "ü.", "Esq.", "Etc.", "etc.",
];

const CLITICS: [&str; 14] = ["'s", "'m", "'d", "'ll", "'re", "'ve", "'t", "’s", "’m", "’d", "’ll", "’re", "’ve", "’t"];
/// Marks that sit before a word (html `PREFIX`) and after it (html `SUFFIX`).
const PREFIX: &str = "([{\"'“‘`$£€¥#«¿¡*&<§=+_";
const SUFFIX: &str = ")]}\"'”’,;:!?%»>*_";
const DT: [&str; 14] = ["a", "an", "the", "this", "these", "those", "some", "any", "every", "each", "no", "another", "all", "both"];
const MD: [&str; 26] = [
    "to", "will", "would", "can", "could", "should", "shall", "may", "might", "must", "'ll", "n't", "not", "did", "do", "does", "don't", "didn't",
    "doesn't", "won't", "can't", "wouldn't", "couldn't", "shouldn't", "please", "let's",
];
const POSS: [&str; 22] = [
    "the", "a", "an", "his", "her", "its", "their", "my", "our", "your", "this", "that", "these", "those", "of", "first", "new", "each", "every",
    "no", "any", "some",
];
const PRON: [&str; 9] = ["i", "we", "they", "you", "he", "she", "it", "who", "which"];

pub fn is_alpha(s: &str) -> bool {
    !s.is_empty() && s.chars().all(char::is_alphabetic)
}

/// Python's `str.isupper()` (html `pyUpper`): a letter in it, and no lower case one.
pub fn py_upper(s: &str) -> bool {
    s.chars().any(char::is_alphabetic) && s == s.to_uppercase() && s != s.to_lowercase()
}

/// A decimal digit (html `\p{Nd}`; digits of other scripts count as plain marks).
fn nd(c: char) -> bool {
    c.is_ascii_digit()
}

fn first(s: &str) -> char {
    s.chars().next().unwrap_or('\0')
}

fn len(s: &str) -> usize {
    s.chars().count()
}

/// A chunk (text between spaces) cut into the marks before it, its words and the marks after it (html `splitChunk`). `next`: the
/// chunk after it, for `No. 5`.
fn split_chunk(chunk: &str, next: &str) -> Vec<String> {
    let mut pre: Vec<String> = Vec::new();
    let mut post: Vec<String> = Vec::new();
    let mut chunk = chunk;
    while !chunk.is_empty() {
        if ABBREV.contains(&chunk) || ((chunk == "No." || chunk == "no.") && next.chars().next().is_some_and(nd)) {
            break;
        }
        if let Some(rest) = chunk.strip_prefix("...") {
            pre.push("...".to_owned());
            chunk = rest;
            continue;
        }
        if CLITICS.contains(&chunk) || CLITICS.contains(&chunk.to_lowercase().as_str()) {
            break;
        }
        let head = first(chunk);
        if PREFIX.contains(head) && len(chunk) > 1 {
            pre.push(head.to_string());
            chunk = &chunk[head.len_utf8()..];
            continue;
        }
        if len(chunk) > 3 {
            if let Some(rest) = chunk.strip_suffix("...") {
                post.insert(0, "...".to_owned());
                chunk = rest;
                continue;
            }
        }
        let mut back = chunk.chars().rev();
        let last = back.next().unwrap_or('\0');
        // The Germans' (a possessive): the mark stays.
        if (last == '\'' || last == '’') && len(chunk) > 2 && matches!(back.next(), Some('s' | 'S')) {
            break;
        }
        if SUFFIX.contains(last) && len(chunk) > 1 {
            post.insert(0, last.to_string());
            chunk = &chunk[..chunk.len() - last.len_utf8()];
            continue;
        }
        if chunk.ends_with('.') && len(chunk) > 1 && !initials(chunk) {
            post.insert(0, ".".to_owned());
            chunk = &chunk[..chunk.len() - 1];
            continue;
        }
        break;
    }
    let mut out = pre;
    out.extend(split_dashes(chunk));
    out.extend(post);
    out
}

/// `U.S.A.`: letter, full stop, letter, full stop ... (html `/^(?:[A-Za-z]\.)+$/`).
fn initials(s: &str) -> bool {
    let c: Vec<char> = s.chars().collect();
    c.len() % 2 == 0 && c.chunks(2).all(|p| p[0].is_ascii_alphabetic() && p[1] == '.')
}

/// The chunk cut at a long dash, `…`, `...` and an en dash that is not between two numbers; each cut mark is a token.
fn split_dashes(chunk: &str) -> Vec<String> {
    let c: Vec<char> = chunk.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut i = 0;
    while i < c.len() {
        let mark = if c[i] == '—' || c[i] == '…' {
            Some(1)
        } else if c[i] == '.' && c.get(i + 1) == Some(&'.') && c.get(i + 2) == Some(&'.') {
            Some(3)
        } else if c[i] == '–' && !(i > 0 && nd(c[i - 1]) && c.get(i + 1).is_some_and(|x| nd(*x))) {
            Some(1)
        } else {
            None
        };
        match mark {
            Some(n) => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                out.push(c[i..i + n].iter().collect());
                i += n;
            }
            None => {
                cur.push(c[i]);
                i += 1;
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The text as tokens, each with whether a space follows it (html `tokenize`).
pub fn tokenize(text: &str) -> Vec<(String, bool)> {
    let mut chunks: Vec<(&str, bool)> = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (chunk, tail) = rest.split_at(end);
        let after = tail.trim_start();
        chunks.push((chunk, after.len() != tail.len()));
        rest = after;
    }
    let mut out = Vec::new();
    for (c, (chunk, space)) in chunks.iter().enumerate() {
        let next = chunks.get(c + 1).map_or("", |n| n.0);
        let toks = split_chunk(chunk, next);
        let count = toks.len();
        for (k, t) in toks.into_iter().enumerate() {
            out.push((t, k + 1 == count && *space));
        }
    }
    out
}

/// spaCy's tag from the token and what stands around it (html `ruleTag`). `quotes`: how many `"` and `'` came before.
pub fn rule_tag(tokens: &[(String, bool)], i: usize, quotes: &mut [usize; 2]) -> &'static str {
    let (t, ws) = (tokens[i].0.as_str(), tokens[i].1);
    let prev = if i > 0 { Some(tokens[i - 1].0.as_str()) } else { None };
    let prev_ws = if i > 0 { tokens[i - 1].1 } else { true };
    let next = tokens.get(i + 1).map(|n| n.0.as_str());
    let low = t.to_lowercase();
    let one = len(t) == 1;
    let digit_start = |s: &str| s.chars().next().is_some_and(nd);
    if one && ".!?".contains(t) {
        return ".";
    }
    if t == "," {
        return ",";
    }
    if t == "(" || t == "[" {
        return "-LRB-";
    }
    if t == ")" || t == "]" {
        return "-RRB-";
    }
    if matches!(t, ";" | ":" | "—" | "–" | "..." | "…") {
        return ":";
    }
    if t == "-" {
        return if prev_ws && ws { ":" } else { "HYPH" };
    }
    if one && "$£€¥".contains(t) {
        return "$";
    }
    if t == "#" {
        return "#";
    }
    if one && "“‘`".contains(t) {
        return "``";
    }
    if t == "”" || t == "’" {
        return "''";
    }
    if t == "\"" || t == "'" {
        let left = prev.is_none() || prev_ws || matches!(prev, Some("(" | "[" | "{"));
        let right = ws || next.is_none();
        let slot = usize::from(t == "'");
        let opening = if left == right { quotes[slot] % 2 == 0 } else { left };
        quotes[slot] += 1;
        return if opening { "``" } else { "''" };
    }
    if digit_start(t) {
        return "CD";
    }
    if matches!(low.as_str(), "hundred" | "thousand" | "million" | "billion" | "trillion") && prev.is_some_and(digit_start) {
        return "CD";
    }
    if low == "that" {
        let n = next.map(str::to_lowercase).unwrap_or_default();
        let before = prev.is_none_or(|p| matches!(p.to_lowercase().as_str(), "of" | "in" | "at" | "on" | "from" | "with" | "for" | "by" | "to" | "all" | "and" | "but"));
        let det = next.is_some_and(|x| first(x).is_alphabetic()) && !PRON.contains(&n.as_str()) && !DT.contains(&n.as_str()) && !n.ends_with("ly") && before;
        return if det { "DT" } else { "IN" };
    }
    if DT.contains(&low.as_str()) {
        return "DT";
    }
    if t == "I" {
        return "PRP";
    }
    if low == "to" {
        return "TO";
    }
    if low == "in" || low == "by" {
        let open = next.is_some_and(|x| first(x).is_alphanumeric() && !matches!(x.to_lowercase().as_str(), "and" | "or" | "but"));
        return if open { "IN" } else { "RP" };
    }
    if low == "am" {
        return if prev.is_some_and(digit_start) { "NN" } else { "VBP" };
    }
    if low == "used" {
        return "VBD";
    }
    if len(t) > 1 && py_upper(t) && is_alpha(t) {
        return "NNP";
    }
    if py_upper(&first(t).to_string()) && i > 0 && !matches!(tokens[i - 1].0.as_str(), "." | "!" | "?" | "\"" | "“" | ":") {
        return "NNP";
    }
    let pl = prev.map(str::to_lowercase);
    if let Some(p) = pl.as_deref() {
        if MD.contains(&p) {
            return "VB";
        }
        if POSS.contains(&p) {
            return "NN";
        }
    }
    "XX"
}

fn apostrophe(c: char) -> bool {
    matches!(c, '\'' | '‘' | '’')
}

/// How many characters at `i` are numbers with `,` or `.` inside: `1,234.5` (html `(?:\p{Nd}?[,.]?\p{Nd})+`).
fn number_len(c: &[char], i: usize) -> usize {
    let digit = |k: usize| c.get(k).is_some_and(|x| nd(*x));
    let sep = |k: usize| c.get(k).is_some_and(|x| matches!(x, ',' | '.'));
    let mut p = i;
    loop {
        let step = if digit(p) {
            if sep(p + 1) && digit(p + 2) {
                3
            } else if digit(p + 1) {
                2
            } else {
                1
            }
        } else if sep(p) && digit(p + 1) {
            2
        } else {
            0
        };
        if step == 0 {
            return p - i;
        }
        p += step;
    }
}

/// A word cut where a lower case letter meets an upper case one, or the end of the word (html `\p{L}*?(?:['‘’]\p{L})*?\p{Ll}(?=\p{Lu})`).
fn camel_len(c: &[char], i: usize) -> Option<usize> {
    let mut k = i;
    let mut plain = true;
    while k < c.len() {
        let ch = c[k];
        if ch.is_alphabetic() {
            if ch.is_lowercase() && c.get(k + 1).is_some_and(|x| x.is_uppercase()) {
                return Some(k + 1 - i);
            }
            if !plain {
                return None;
            }
            k += 1;
        } else if apostrophe(ch) && c.get(k + 1).is_some_and(|x| x.is_alphabetic()) {
            plain = false;
            k += 2;
        } else {
            return None;
        }
    }
    None
}

/// A word cut into its parts: letters with an apostrophe inside, numbers, runs of `-` and `_`, other marks (html `subtokenize`).
/// A mark that no part takes (an apostrophe between a letter and a mark) is dropped, as the html's pattern does.
pub fn subtokenize(word: &str) -> Vec<String> {
    let c: Vec<char> = word.chars().collect();
    let n = c.len();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < n {
        let ch = c[i];
        let run = |from: usize, ok: &dyn Fn(char) -> bool| (from..n).take_while(|k| ok(c[*k])).count();
        let end = if crate::pron::mark(ch).is_some() {
            // The mark of a `/phonemes/` rule (`pron.rs`).
            i + 1
        } else if i == 0 && apostrophe(ch) {
            // `^['‘’]+`
            i + run(0, &apostrophe)
        } else if ch.is_uppercase() && c.get(i + 1).is_some_and(|x| x.is_uppercase()) && c.get(i + 2).is_some_and(|x| x.is_lowercase()) {
            i + 1
        } else if i == 0 && ch == '-' && number_len(&c, 1) > 0 {
            1 + number_len(&c, 1)
        } else if number_len(&c, i) > 0 {
            i + number_len(&c, i)
        } else if ch == '-' || ch == '_' {
            i + run(i, &|x: char| x == '-' || x == '_')
        } else if apostrophe(ch) && run(i, &apostrophe) >= 2 {
            i + run(i, &apostrophe)
        } else if let Some(m) = camel_len(&c, i) {
            i + m
        } else if ch.is_alphabetic() {
            let mut k = i + run(i, &char::is_alphabetic);
            while k + 1 < n && apostrophe(c[k]) && c[k + 1].is_alphabetic() {
                k += 2;
            }
            k
        } else if !apostrophe(ch) && !nd(ch) {
            i + 1
        } else if apostrophe(ch) && (i..n).all(|k| apostrophe(c[k])) {
            n
        } else {
            i
        };
        if end > i {
            out.push(c[i..end].iter().collect());
            i = end;
        } else {
            // Nothing takes this mark.
            i += 1;
        }
    }
    out
}
