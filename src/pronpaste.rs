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
        out.extend(pron::parse(&line));
    }
    out
}
