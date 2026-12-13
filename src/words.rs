//! When each word of a sentence is spoken: the port of html `phonemeWords`, `wordTimes` and `textWords` (html 493-556). The model gives
//! the length of every token; the phonemes of the sentence are cut into words at the spaces and matched to the words of the text.

use std::collections::HashSet;

/// A run of phonemes between spaces that holds a letter. `from`: the token of its first phoneme, `to`: one past its last (so the
/// sound of the run ends where token `to` starts), `len`: its letters.
pub struct Run {
    pub from: usize,
    pub to: usize,
    pub len: usize,
}

/// The runs of the phonemes `ps`. `base`: the phonemes before `ps` in the call; token 0 is the pad, so `ps[0]` is token `base + 1`.
pub fn runs(ps: &[char], base: usize) -> Vec<Run> {
    let mut out = Vec::new();
    let mut k = 0;
    for part in ps.split(|c| *c == ' ') {
        let len = part.iter().filter(|c| c.is_alphanumeric()).count();
        // Marks alone are not a word.
        if len > 0 {
            out.push(Run { from: base + k + 1, to: base + k + 1 + part.len(), len });
        }
        k += part.len() + 1;
    }
    out
}

/// The words of a text as the reader shows them: runs between white space that hold a letter or a digit, as byte ranges.
pub fn text_words(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in text.char_indices() {
        match (c.is_whitespace(), start) {
            (true, Some(a)) => {
                out.push((a, i));
                start = None;
            }
            (false, None) => start = Some(i),
            _ => {}
        }
    }
    if let Some(a) = start {
        out.push((a, text.len()));
    }
    out.retain(|&(a, b)| text[a..b].chars().any(char::is_alphanumeric));
    out
}

/// [start, end] in seconds for each text word. `ps`, `base`: the phonemes of the sentence and those before it. `at`: where each
/// token starts, with the end of the last one. `counts`, `lens`: for each text word, how many runs and how many phoneme letters it
/// makes on its own. When the counts add up to the runs of the sentence, each word gets its own runs. Otherwise (numbers, two short
/// words run together) the letters of the sentence are shared out by the length of each word, and a cut that lands near a space moves
/// to it. Empty when there is nothing to go by.
pub fn times(ps: &[char], base: usize, at: &[f32], counts: &[usize], lens: &[usize]) -> Vec<(f32, f32)> {
    let pw = runs(ps, base);
    let n = counts.len();
    if pw.is_empty() || n == 0 || at.is_empty() || lens.len() != n {
        return Vec::new();
    }
    let time = |token: usize| at.get(token).or(at.last()).copied().unwrap_or(0.0);
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(n);
    if counts.iter().sum::<usize>() == pw.len() {
        let mut w = 0;
        for &c in counts {
            if c == 0 {
                let t = if w < pw.len() { time(pw[w].from) } else { time(pw[pw.len() - 1].to) };
                out.push((t, t));
            } else {
                out.push((time(pw[w].from), time(pw[w + c - 1].to)));
                w += c;
            }
        }
    } else {
        // The token of each phoneme letter, and where each run starts among the letters.
        let mut letters: Vec<usize> = Vec::new();
        let mut starts: HashSet<usize> = HashSet::new();
        for p in &pw {
            starts.insert(letters.len());
            for k in p.from..p.to {
                if ps.get(k - base - 1).is_some_and(|c| c.is_alphanumeric()) {
                    letters.push(k);
                }
            }
        }
        starts.insert(letters.len());
        if letters.is_empty() {
            return Vec::new();
        }
        let total: usize = lens.iter().sum();
        let denom = if total > 0 { total } else { n };
        let (mut acc, mut prev) = (0usize, 0usize);
        for w in 0..n {
            acc += if total > 0 { lens[w] } else { 1 };
            let mut cut = if w == n - 1 { letters.len() } else { (acc as f32 / denom as f32 * letters.len() as f32).round() as usize };
            for d in [0i64, 1, -1, 2, -2] {
                let near = cut as i64 + d;
                if near >= 0 && starts.contains(&(near as usize)) {
                    cut = near as usize;
                    break;
                }
            }
            cut = cut.max(prev).min(letters.len());
            if cut > prev {
                out.push((time(letters[prev]), time(letters[cut - 1] + 1)));
            } else {
                let t = time(letters[prev.min(letters.len() - 1)]);
                out.push((t, t));
            }
            prev = cut;
        }
    }
    // The highlight moves on halfway through the pause between two words.
    for w in 0..out.len().saturating_sub(1) {
        if out[w + 1].0 > out[w].1 {
            let mid = (out[w].1 + out[w + 1].0) / 2.0;
            out[w].1 = mid;
            out[w + 1].0 = mid;
        }
    }
    out
}
