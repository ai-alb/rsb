//! Read aloud: the answer of an LLM for the pronunciation list (`design.md` D3, `LLM paste`). The answer is `word = spoken as`
//! lines, as the list itself. Chat pages add mark-up round them, which is taken away here.

use crate::pron;

/// A line of pasted text without the mark-up of chat pages: back ticks, bold marks, bullets and list numbers (`1. `, `2) `, then
/// a space).
fn bare(raw: &str) -> String {
    let plain = raw.replace('`', "").replace("**", "");
    let line = plain.trim().trim_start_matches(['-', '*', '+', '>', '\u{2022}', ' ', '\t']);
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    match line[digits..].chars().next() {
        Some('.' | ')') if digits > 0 && line[digits + 1..].starts_with(char::is_whitespace) => line[digits + 1..].trim_start().to_owned(),
        _ => line.to_owned(),
    }
}

/// Spellings of sounds that LLMs write, and the voice's own letters for them. Longest first. None of the left sides is in the
/// British dictionaries, except `tʃ` (83 of 198000 sounds, across a syllable), so no sound of the voice is changed by mistake.
const SWAPS: [(&str, &str); 17] = [
    ("əʊ", "Q"),
    ("oʊ", "Q"),
    ("eɪ", "A"),
    ("aɪ", "I"),
    ("aʊ", "W"),
    ("ɔɪ", "Y"),
    ("eə", "ɛː"),
    ("ɛə", "ɛː"),
    ("dʒ", "ʤ"),
    ("tʃ", "ʧ"),
    ("g", "ɡ"),
    ("r", "ɹ"),
    (":", "ː"),
    ("'", "ˈ"),
    ("\u{2019}", "ˈ"),
    ("e", "ɛ"),
    ("æ", "a"),
];

/// The sounds between the slashes of `said` in the voice's own letters (`əʊ` is `Q`). A respelling stays as it is.
fn voice_letters(said: &str) -> String {
    let Some(inner) = said.strip_prefix('/').and_then(|s| s.strip_suffix('/')) else { return said.to_owned() };
    let mut out = inner.to_owned();
    for (from, to) in SWAPS {
        out = out.replace(from, to);
    }
    format!("/{out}/")
}

/// The answer for a word says `?`: the LLM could not tell. The word is not added and not marked as checked.
pub fn unsure(said: &str) -> bool {
    said.trim().trim_matches('/').trim() == "?"
}

fn is_end(line: &str) -> bool {
    line.trim_end_matches('.').eq_ignore_ascii_case("end")
}

/// The answer is whole: it has its `END` line.
pub fn ended(text: &str) -> bool {
    text.lines().any(|raw| is_end(&bare(raw)))
}

/// The `word = spoken as` lines of pasted text. Lines of a code block fence, the line `END` and lines without `=` give nothing.
pub fn answer_lines(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = bare(raw);
        if line.is_empty() || is_end(&line) {
            continue;
        }
        out.extend(pron::parse(&line).into_iter().map(|(word, said)| (word, voice_letters(&said))));
    }
    out
}
