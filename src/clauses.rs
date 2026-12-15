//! Read aloud: a sentence cut into clauses, each made by the model in a call of its own (`design.md` D3 Clause calls). The text of a
//! clause as the model gets it, the clauses before it that go in its call, and the silence after it.

use crate::chunks::{abbreviation, Sentence};

/// Clauses before a clause that go in its call, so that it does not start flat.
const CONTEXT: usize = 2;
/// Silence after a clause in seconds, by the mark that ends it. Values of the ear test (`b5-clean.wav`, user 2026-12-14).
const AFTER_DOTS: f32 = 0.35;
const AFTER_COMMA: f32 = 0.05;
const AFTER_OTHER: f32 = 0.2;
/// A clause that ends in a comma is joined to the next one while the two together have at most this many words (`Yes, she said.`):
/// each in a call of its own, `Yes,` was said as a sentence of its own and `she said.` started flat (user 2026-12-14).
const JOIN_WORDS: usize = 8;
/// A closing quote or bracket after a mark stays with the clause.
const CLOSERS: [char; 6] = ['"', '\'', ')', ']', '\u{201D}', '\u{2019}'];

fn mark(c: char) -> bool {
    matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '\u{2026}')
}

/// One clause: its bytes in the block text, without the white space around it.
#[derive(Clone, Copy)]
pub struct Clause<'a> {
    pub block: usize,
    pub whole: &'a str,
    pub from: usize,
    pub to: usize,
}

impl Clause<'_> {
    fn text(&self) -> &str {
        &self.whole[self.from..self.to]
    }

    /// The text without its end, and the end: marks, closing quotes and white space.
    fn parts(&self) -> (&str, &str) {
        let text = self.text();
        let body = text.trim_end_matches(|c: char| c.is_whitespace() || mark(c) || CLOSERS.contains(&c));
        (body, &text[body.len()..])
    }

    /// The text for the model. A clause that ends in `,` `;` `:` `…` or dots ends in a full stop, so that the model says it as the
    /// end of a sentence and not as a part that goes on. `?` and `!` stay. A run of numbers or single capitals gets commas (`listed`).
    pub fn spoken(&self) -> String {
        close_gaps(&self.model_text())
    }

    /// `spoken` before the gaps before marks are closed.
    fn model_text(&self) -> String {
        let (body, tail) = self.parts();
        if tail.contains(['?', '!']) || !tail.contains(mark) {
            return bracketed(&listed(self.text()));
        }
        let mut out = bracketed(&listed(body));
        out.push('.');
        out.extend(tail.chars().filter(|c| CLOSERS.contains(c)));
        out
    }

    /// The clause ends in `,` `;` `:`: it goes on in the next one, so no sound before it is cut away there.
    fn goes_on(&self) -> bool {
        matches!(self.parts().1.chars().rev().find(|&c| mark(c)), Some(',' | ';' | ':'))
    }

    /// Silence after the clause, in seconds.
    pub fn gap(&self) -> f32 {
        let tail = self.parts().1;
        if tail.contains('\u{2026}') || tail.matches('.').count() >= 2 {
            AFTER_DOTS
        } else if tail.contains(',') {
            AFTER_COMMA
        } else {
            AFTER_OTHER
        }
    }

    pub fn has_letter(&self) -> bool {
        self.text().chars().any(char::is_alphanumeric)
    }
}

impl<'a> Clause<'a> {
    /// The clause cut in two at a space near the middle, for a clause too long for one call (html `splitAt`, `research.md` N15). The
    /// cut is just after the white space, so each half has no white space at its ends. Preferred: after `, ; : ) ]`, a dash or a quote, if
    /// that space is within a quarter of the length from the middle; else any space within 40 % of it; else the nearest space at any
    /// distance (R14, user 2026-12-15; the html has none): the nearest one wins. No space at all: cut in the middle at a char. None for one char.
    pub fn halves(&self) -> Option<(Clause<'a>, Clause<'a>)> {
        let chars: Vec<(usize, char)> = self.text().char_indices().collect();
        let n = chars.len();
        let mid = n as f32 / 2.0;
        // (byte of the space, byte after it, distance from the middle in chars)
        let (mut strong, mut weak, mut any): (Option<(usize, usize, f32)>, Option<(usize, usize, f32)>, Option<(usize, usize, f32)>) = (None, None, None);
        let mut i = 1;
        while i < n {
            if !chars[i].1.is_whitespace() || chars[i - 1].1.is_whitespace() {
                i += 1;
                continue;
            }
            let mut k = i;
            while k < n && chars[k].1.is_whitespace() {
                k += 1;
            }
            if k >= n {
                break;
            }
            let d = (k as f32 - mid).abs();
            let found = (chars[i].0, chars[k].0, d);
            if "\u{2014}\u{2013},;:)]\"\u{201D}\u{2019}".contains(chars[i - 1].1) && d < n as f32 * 0.25 && strong.is_none_or(|s| d < s.2) {
                strong = Some(found);
            }
            if d < n as f32 * 0.4 && weak.is_none_or(|w| d < w.2) {
                weak = Some(found);
            }
            if any.is_none_or(|a| d < a.2) {
                any = Some(found);
            }
            i = k;
        }
        let Some((stop, next, _)) = strong.or(weak).or(any) else {
            // No inner space (a long unbroken string): cut in the middle at a char, or its end is never read (R33).
            let (cut, _) = *chars.get(n / 2).filter(|_| n > 1)?;
            return Some((Clause { to: self.from + cut, ..*self }, Clause { from: self.from + cut, ..*self }));
        };
        let first = Clause { to: self.from + stop, ..*self };
        let second = Clause { from: self.from + next, ..*self };
        Some((first, second))
    }
}

/// What an item of a list with no marks is: a number (`341`, `$40,354`, `21st`) or a capital letter alone (`T`).
#[derive(Clone, Copy, PartialEq)]
enum ListItem {
    Number,
    Letter,
}

/// The kind of item the word is, None for any other word. `word` has no mark at its end.
fn list_item(word: &str) -> Option<ListItem> {
    let digits = word.trim_start_matches(['$', '\u{a3}', '\u{20ac}']);
    let first = digits.chars().next()?;
    if first.is_ascii_digit() && digits.ends_with(|c: char| c.is_ascii_alphanumeric()) && digits.chars().all(|c| c.is_ascii_alphanumeric() || c == ',' || c == '.') {
        return Some(ListItem::Number);
    }
    (word.len() == 1 && first.is_ascii_uppercase()).then_some(ListItem::Letter)
}

/// The text with a comma after each item of a run of two or more numbers, or two or more capitals alone, that have no mark between
/// them: `341 980 164` is said as `341, 980, 164`, `T Q L` as `T, Q, L`. Only the text for the model: the words of the text, the
/// clauses and the highlight stay as they are. Without a mark the model says the run as one stream (R18, user 2026-12-15; the html
/// does the same). A number written in groups with spaces (`1 000 000`) is one item (`numbers::group_len`).
fn listed(text: &str) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    let last = words.len() - 1;
    // The words of a number in groups after its first word: no comma before them.
    let mut joined = vec![false; words.len()];
    let mut at = 0;
    while at < words.len() {
        let n = crate::numbers::group_len(&words, at);
        joined[at + 1..=at + n].fill(true);
        at += n + 1;
    }
    // The end of the clause may have marks: they do not count for the last word.
    let kinds: Vec<Option<ListItem>> = words
        .iter()
        .enumerate()
        .map(|(i, w)| list_item(if i == last { w.trim_end_matches(|c: char| mark(c) || CLOSERS.contains(&c)) } else { *w }))
        .collect();
    let mut out = String::with_capacity(text.len() + words.len());
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(w);
        if kinds[i].is_some() && i < last && kinds[i] == kinds[i + 1] && !joined[i + 1] {
            out.push(',');
        }
    }
    out
}

/// The text with a comma before and after a bracketed aside, `He sat (the cat) down.` as `He sat, (the cat), down.`: a pair of
/// brackets is said like a pair of commas (user 2026-12-15, Claude lean). Only the text for the model, as `listed`. Only a pair
/// with two letters or more inside (not `[12]`, `(1)`), a comma only where a word comes before the open / after the close.
fn bracketed(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut rest = text;
    while let Some(open) = rest.find(['(', '[']) {
        let close = if rest[open..].starts_with('(') { ')' } else { ']' };
        let inner = &rest[open + 1..];
        let end = inner.find(['(', '[', ')', ']']).filter(|&e| inner[e..].starts_with(close) && inner[..e].chars().filter(|c| c.is_alphabetic()).count() >= 2);
        let Some(end) = end else {
            out.push_str(&rest[..=open]);
            rest = &rest[open + 1..];
            continue;
        };
        let head = &rest[..open];
        let body = head.trim_end();
        out.push_str(body);
        if body.ends_with(char::is_alphanumeric) {
            out.push(',');
        }
        out.push_str(&head[body.len()..]);
        out.push_str(&rest[open..open + end + 2]);
        rest = &rest[open + end + 2..];
        if rest.starts_with(' ') && rest.trim_start().starts_with(char::is_alphanumeric) {
            out.push(',');
        }
    }
    out.push_str(rest);
    out
}

/// The text without white space before `. , ; : ! ? …`. A note mark that is left out of the read text (`Society1.`) leaves a gap there
/// (`Society .`); the html closes it (`ttsSentences`, html 3376). Only the text for the model.
fn close_gaps(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if mark(c) {
            let keep = out.trim_end().len();
            out.truncate(keep);
        }
        out.push(c);
    }
    out
}

/// The text ends in a comma (closing quotes and white space after it do not count).
fn ends_in_comma(text: &str) -> bool {
    let body = text.trim_end_matches(|c: char| c.is_whitespace() || mark(c) || CLOSERS.contains(&c));
    text[body.len()..].chars().rev().find(|&c| mark(c)) == Some(',')
}

/// The clauses of the sentence `from..to` of a block: cut after a run of marks (and closing quotes) before a space, but not after an
/// abbreviation. A part without a letter (`…` alone) goes with the clause before it, or the one after it. Never empty.
pub fn split<'a>(block: usize, whole: &'a str, from: usize, to: usize) -> Vec<Clause<'a>> {
    let text = &whole[from..to];
    let mut cuts = Vec::new();
    let mut run = false;
    for (i, ch) in text.char_indices() {
        if ch.is_whitespace() && run && !abbreviation(&text[..i], &text[i..]) {
            cuts.push(i);
        }
        run = mark(ch) || (run && CLOSERS.contains(&ch));
    }
    let mut found: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    for end in cuts.into_iter().chain(std::iter::once(text.len())) {
        let piece = &text[start..end];
        let lead = piece.len() - piece.trim_start().len();
        let stop = start + piece.trim_end().len();
        if piece.chars().any(char::is_alphanumeric) {
            found.push((start + lead, stop));
            start = end;
        } else if let Some(last) = found.last_mut() {
            last.1 = last.1.max(stop);
            start = end;
        }
    }
    if found.is_empty() {
        found.push((0, text.len()));
    }
    let mut joined: Vec<(usize, usize)> = Vec::new();
    for (a, b) in found {
        if let Some(last) = joined.last_mut() {
            let before = &text[last.0..last.1];
            if ends_in_comma(before) && before.split_whitespace().count() + text[a..b].split_whitespace().count() <= JOIN_WORDS {
                last.1 = b;
                continue;
            }
        }
        joined.push((a, b));
    }
    joined.into_iter().map(|(a, b)| Clause { block, whole, from: from + a, to: from + b }).collect()
}

/// The clauses that go in the call of clause `k` of sentence `at`: the (up to) `CONTEXT` clauses before it in its block, oldest first.
/// None when the clause right before it goes on in this one.
pub fn context<'a>(list: &[Sentence<'a>], at: usize, clauses: &[Clause<'a>], k: usize) -> Vec<Clause<'a>> {
    let Some(first) = clauses.first() else { return Vec::new() };
    let mut before: Vec<Clause<'a>> = Vec::new();
    for s in &list[at.saturating_sub(CONTEXT)..at] {
        if s.block == first.block {
            before.extend(split(s.block, s.whole, s.from, s.to).into_iter().filter(Clause::has_letter));
        }
    }
    before.extend_from_slice(&clauses[..k.min(clauses.len())]);
    if before.last().is_none_or(Clause::goes_on) {
        return Vec::new();
    }
    before.split_off(before.len().saturating_sub(CONTEXT))
}
