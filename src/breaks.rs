//! Read aloud: where to cut a long sentence that has no mark to cut at (`chunks::cut`). The cut goes where a reader would take a
//! breath: before a word that opens a clause, never right after a word that belongs to what follows (`design.md` D3, Long sentence
//! cut; `research.md` N25).

/// Words after which a part never ends: article, preposition, conjunction, `to`, `not`, auxiliary verb, subject pronoun (`and then`).
const KEEP_WITH_NEXT: &[&str] = &[
    "a", "an", "the", "this", "that", "these", "those", "my", "your", "his", "her", "its", "our", "their", "of", "in", "on", "at", "by",
    "for", "from", "with", "into", "onto", "over", "under", "through", "across", "against", "along", "around", "behind", "toward",
    "towards", "upon", "within", "without", "during", "about", "above", "after", "before", "between", "beyond", "near", "off", "out",
    "past", "than", "and", "but", "or", "nor", "so", "yet", "while", "until", "when", "where", "because", "although", "though", "if",
    "as", "since", "unless", "whether", "whereas", "to", "not", "no", "then", "is", "was", "were", "are", "be", "been", "being", "am",
    "had", "has", "have", "did", "do", "does", "will", "would", "can", "could", "shall", "should", "may", "might", "must", "i", "he",
    "she", "we", "they", "it", "you",
];
/// Words that open a clause: the best place to cut is right before one.
const OPENERS: &[&str] = &[
    "and", "but", "or", "so", "yet", "while", "until", "when", "where", "because", "although", "though", "if", "as", "after", "before",
    "since", "that", "which", "who", "whom", "whose", "unless", "whether", "whereas",
];
/// Prepositions that open a phrase: a cut right before one is second best (`of` and `to` hold too close to the word before).
const PREPOSITIONS: &[&str] = &[
    "in", "on", "at", "by", "for", "from", "with", "into", "onto", "over", "under", "through", "across", "against", "along", "around",
    "behind", "toward", "towards", "upon", "within", "without", "during", "about", "between", "beyond", "near",
];
/// A part cut for length has at least this many bytes, and so has what is left of its sentence after the cut.
const PART_MIN: usize = 100;
const TAIL_MIN: usize = 60;

/// A word without the marks around it, in lower case.
fn bare(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

/// A sentence end (white space after an end mark) or the end of the text lies less than `TAIL_MIN` bytes after byte `from`. Looks no
/// further than `TAIL_MIN`, so a long text with no mark stays cheap.
fn ends_soon(text: &str, from: usize) -> bool {
    let mut prev = ' ';
    for (k, c) in text[from..].char_indices() {
        if k >= TAIL_MIN {
            return false;
        }
        if c.is_whitespace() && matches!(prev, '.' | '!' | '?' | '\u{2026}') {
            return true;
        }
        prev = c;
    }
    true
}

/// The byte of the white space where the part that starts at `start` is cut. `hard`: the first white space more than 250 bytes in,
/// where the part is cut when nothing in it is better. Best: after a mark (`,` `;` `:` dash), then before a clause opener, then before
/// a preposition, else the latest place. A later place wins a tie.
pub fn best_cut(text: &str, start: usize, hard: usize) -> usize {
    let mut best: Option<(u8, usize)> = None;
    for (k, c) in text[start..].char_indices() {
        let at = start + k;
        if at > hard {
            break;
        }
        // The first white space of a run, far enough from the start.
        if !c.is_whitespace() || k < PART_MIN || text[..at].chars().next_back().is_none_or(char::is_whitespace) {
            continue;
        }
        let (Some(last), Some(next)) = (text[start..at].split_whitespace().next_back(), text[at..].split_whitespace().next()) else { continue };
        if KEEP_WITH_NEXT.contains(&bare(last).as_str()) || ends_soon(text, at) {
            continue;
        }
        let next = bare(next);
        let score = if last.ends_with([',', ';', ':', '\u{2014}', '\u{2013}']) {
            4
        } else if OPENERS.contains(&next.as_str()) {
            3
        } else {
            u8::from(PREPOSITIONS.contains(&next.as_str()))
        };
        if best.is_none_or(|(top, _)| score >= top) {
            best = Some((score, at));
        }
    }
    best.map_or(hard, |(_, at)| at)
}
