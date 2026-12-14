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
    /// end of a sentence and not as a part that goes on. `?` and `!` stay.
    pub fn spoken(&self) -> String {
        let (body, tail) = self.parts();
        if tail.contains(['?', '!']) || !tail.contains(mark) {
            return self.text().to_owned();
        }
        let mut out = body.to_owned();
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
