//! The text of a block as the voice gets it (html `ttsIsNote`, `ttsBlank`, 3345-3356): note call-outs, `[12]`, superscript digits and
//! web addresses are left out; so are words of other scripts (Han, kana, Cyrillic: the voice has no sound for them, `review.md` R23),
//! with the comma after them and the brackets they leave empty. A left out character becomes spaces of the same byte length, so
//! every offset in the block (word marks, a click) stays where it was.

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

/// A letter of the Latin script, or an accent on one: the voice reads no other.
pub fn latin(c: char) -> bool {
    (c.is_alphabetic() && (c < '\u{250}' || ('\u{1E00}'..='\u{1EFF}').contains(&c))) || ('\u{300}'..='\u{36F}').contains(&c)
}

/// A letter of another script, or a mark of CJK text (ideographic and full width forms).
fn foreign(c: char) -> bool {
    (c.is_alphabetic() && !latin(c)) || ('\u{3000}'..='\u{303F}').contains(&c) || ('\u{FF00}'..='\u{FFEF}').contains(&c)
}

/// Letters of other scripts are left out, and a `,` or `;` that follows them (`(黑社會, Black Society)` is read `(Black Society)`).
/// Then a `(` `)` or `[` `]` pair with nothing but left out text and spaces between is left out too.
fn foreign_words(text: &str, gone: &mut [bool]) {
    let mut after = false;
    for (at, c) in text.char_indices() {
        if foreign(c) {
            cut(gone, at, at + c.len_utf8());
            after = true;
        } else if matches!(c, ',' | ';') && after {
            cut(gone, at, at + 1);
        } else if !c.is_whitespace() {
            after = false;
        }
    }
    let marks: Vec<(usize, char)> = text.char_indices().collect();
    for (k, &(at, c)) in marks.iter().enumerate() {
        let close = match c {
            '(' => ')',
            '[' => ']',
            _ => continue,
        };
        if gone[at] {
            continue;
        }
        let mut seen = false;
        for &(to, d) in &marks[k + 1..] {
            if gone[to] {
                seen = true;
            } else if !d.is_whitespace() {
                if d == close && seen {
                    cut(gone, at, at + 1);
                    cut(gone, to, to + 1);
                }
                break;
            }
        }
    }
}

/// The byte ranges of the note call-outs of a block.
fn notes<'a>(book: &'a Book, block: &'a Block) -> impl Iterator<Item = (usize, usize)> + 'a {
    block.spans.iter().filter(move |s| is_note(book, block, s)).map(|s| (s.start, s.end))
}

/// Selected text without the note call-outs of the book (egui gives the text of the screen: the mark `1` of `Society1` is in it).
/// Each line is looked up in the blocks; the first block that has it with a call-out inside decides. No such block, or nothing
/// left without the marks: the text as it is. Other text (links, brackets, other scripts) stays: it is the user's copy.
pub fn selection(book: &Book, text: &str) -> String {
    // The lines of a selection lie one after the other in the book: each is looked up from the block of the line before (R37).
    let mut hint = 0;
    text.split('\n').map(|line| without_notes(book, line, &mut hint)).collect::<Vec<_>>().join("\n")
}

fn without_notes(book: &Book, line: &str, hint: &mut usize) -> String {
    // A zero width glyph stands before an indented block (`inline.rs`); it is no text of the block.
    let probe = line.replace('\u{200B}', "");
    if probe.trim().is_empty() {
        return line.to_owned();
    }
    let start = (*hint).min(book.blocks.len());
    for (n, block) in book.blocks.iter().enumerate().skip(start).chain(book.blocks.iter().enumerate().take(start)) {
        let Some(from) = block.text.find(probe.as_str()) else { continue };
        *hint = n;
        let to = from + probe.len();
        let marks: Vec<(usize, usize)> = notes(book, block).filter(|&(a, b)| a < to && b > from).collect();
        if marks.is_empty() {
            continue;
        }
        let kept: String = block.text[from..to].char_indices().filter(|&(i, _)| !marks.iter().any(|&(a, b)| from + i >= a && from + i < b)).map(|(_, c)| c).collect();
        if !kept.trim().is_empty() {
            return kept;
        }
    }
    line.to_owned()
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
    for (from, to) in notes(book, block) {
        cut(&mut gone, from, to);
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
    foreign_words(text, &mut gone);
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
