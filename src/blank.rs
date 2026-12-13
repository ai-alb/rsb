//! The text of a block as the voice gets it (html `ttsIsNote`, `ttsBlank`, 3345-3356): note call-outs, `[12]`, superscript digits and
//! web addresses are left out. A left out character becomes spaces of the same byte length, so every offset in the block (word
//! marks, a click) stays where it was.

use crate::css::Raise;
use crate::epub::{Block, Book, Call, Link, Span};

/// The text of a mark without the spaces and brackets around it.
fn inner(text: &str) -> &str {
    text.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '[' | '(')).trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ']' | ')'))
}

/// One to three digits.
fn digits(text: &str) -> bool {
    (1..=3).contains(&text.chars().count()) && text.chars().all(|c| c.is_ascii_digit())
}

/// The text of a note mark: a number, `*`, `†`, `‡` or one letter (html `TTS_MARK`).
fn is_mark(text: &str) -> bool {
    let t = inner(text);
    digits(t) || (t.chars().count() == 1 && t.chars().all(|c| c.is_ascii_alphabetic() || matches!(c, '*' | '†' | '‡')))
}

/// A link that is only a note call-out: the book says so, or the mark is raised or only digits (html `ttsIsNote`).
fn is_note(book: &Book, block: &Block, span: &Span) -> bool {
    let Some(link) = span.link else { return false };
    let text = &block.text[span.start..span.end];
    if !is_mark(text) || matches!(book.links.get(link), Some(Link::Url(_))) {
        return false;
    }
    span.call == Call::Yes || span.style.raise != Raise::None || digits(inner(text))
}

/// `[12]` or `[*]` at the start of `rest`: its length in bytes.
fn bracket(rest: &str) -> Option<usize> {
    let body = rest.strip_prefix('[')?;
    let end = body.find(']')?;
    (digits(&body[..end]) || matches!(&body[..end], "*" | "†" | "‡")).then_some(end + 2)
}

/// A web address at the start of `rest`: the bytes to blank, and the bytes it has all in all. The punctuation that closes the
/// sentence after the address stays.
fn address(rest: &str) -> Option<(usize, usize)> {
    let head = ["https://", "http://", "www."].into_iter().find(|p| rest.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)))?;
    let whole = rest[head.len()..].find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"')).map_or(rest.len(), |n| head.len() + n);
    if whole == head.len() {
        return None;
    }
    let kept = rest[..whole].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '\'', '"', '\u{201D}', '\u{2019}']).len();
    Some((kept, whole))
}

fn is_super(c: char) -> bool {
    matches!(c, '⁰' | '¹' | '²' | '³' | '⁴' | '⁵' | '⁶' | '⁷' | '⁸' | '⁹')
}

fn cut(gone: &mut [bool], from: usize, to: usize) {
    for g in &mut gone[from..to] {
        *g = true;
    }
}

/// The text of `block` for the voice.
pub fn spoken(book: &Book, block: &Block) -> String {
    let text = block.text.as_str();
    let mut gone = vec![false; text.len()];
    for span in &block.spans {
        if is_note(book, block, span) {
            cut(&mut gone, span.start, span.end);
        }
    }
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        let mut step = c.len_utf8();
        if let Some(n) = bracket(rest) {
            cut(&mut gone, at, at + n);
            step = n;
        } else if let Some((kept, whole)) = address(rest) {
            cut(&mut gone, at, at + kept);
            step = whole;
        } else if is_super(c) {
            step = rest.chars().take_while(|&c| is_super(c)).map(char::len_utf8).sum();
            cut(&mut gone, at, at + step);
        }
        at += step;
    }
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        if gone[i] {
            for _ in 0..c.len_utf8() {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
    }
    out
}
