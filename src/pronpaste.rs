//! Read aloud: the answer of an LLM for the pronunciation list (`design.md` D3, `LLM paste`). The answer is `word = spoken as`
//! lines, as the list itself. Chat pages add mark-up round them, which is taken away here.

use crate::pron;

/// The `word = spoken as` lines of pasted text. Mark-up is ignored: back ticks, bold marks, bullets and list numbers (`1. `, `2) `, then a space).
/// Lines of a code block fence, the line `END` and lines without `=` give nothing.
pub fn answer_lines(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let plain = raw.replace('`', "").replace("**", "");
        let line = plain.trim().trim_start_matches(['-', '*', '+', '>', '\u{2022}', ' ', '\t']);
        let digits = line.chars().take_while(char::is_ascii_digit).count();
        let line = match line[digits..].chars().next() {
            Some('.' | ')') if digits > 0 && line[digits + 1..].starts_with(char::is_whitespace) => line[digits + 1..].trim_start(),
            _ => line,
        };
        if line.is_empty() || line.eq_ignore_ascii_case("end") {
            continue;
        }
        out.extend(pron::parse(line));
    }
    out
}
