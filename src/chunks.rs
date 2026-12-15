//! Read aloud: the sentences of the text, the sound of one sentence made clause by clause and the pause after it (`design.md` D3,
//! Clause calls). The model gets one clause at a time (`clauses.rs`), with the clauses before it as context.

use std::collections::HashMap;
use std::time::Duration;

use ort::session::Session;
use ort::value::Tensor;

use crate::clauses::{self, Clause};
use crate::g2p::{self, Json};
use crate::names::Names;
use crate::phonemize::Phonemizer;
use crate::voice::RATE;
use crate::words;

/// The graph output of the model's token lengths in frames (html `DURATIONS`); `onnxpatch` adds it.
pub const DURATIONS: &str = "/Clip_output_0";
/// One frame in seconds (25 ms at 24 kHz). The sound comes about 3 frames before the lengths say (html `LEAD`).
const FRAME: f32 = 0.025;
const AHEAD: f32 = 3.0 * FRAME;

/// Phonemes that one call may have: the clause and the clauses before it. The oldest of those goes first when there are more. The
/// most the model takes (user 2026-12-15: 380 had no reason).
const FULL: usize = g2p::MOST;
/// Silence that `trim` keeps before the first sound and after the last, in milliseconds.
const LEAD: usize = 40;
const TAIL: usize = 120;
/// Seconds kept before a clicked word when the sound ahead of it is cut away and no quiet place is found.
const CUT_LEAD: f32 = 0.03;
/// The fade at the two cut edges, in milliseconds: a cut in the middle of a wave clicks.
const FADE: usize = 5;
/// Where the sound of the clauses before a clause is cut away: the middle of the last stretch of `QUIET_RUN` windows of 10 ms in the
/// `LOOK` seconds before the clause whose rms is below `QUIET_RMS` (ear test `b5-clean.wav`, user 2026-12-14). None: no context.
const LOOK: f32 = 0.2;
const QUIET_RMS: f32 = 0.01;
const QUIET_RUN: usize = 4;
/// Sound louder than this between the quiet place and the clause is the end of the clause before (the burst of a `t` after its silent
/// closure: `What? Yes.` cut in the closure gave `tyes`, user 2026-12-14): no cut then, the clause is made alone.
const QUIET_AFTER: f32 = 0.03;

/// One sentence: its block, the text of the block and its bytes in that text.
#[derive(Clone, Copy)]
pub struct Sentence<'a> {
    pub block: usize,
    pub whole: &'a str,
    pub from: usize,
    pub to: usize,
}

/// A word of the text and when its sound starts, in seconds of the call's samples.
pub struct Timed {
    pub block: usize,
    pub from: usize,
    pub to: usize,
    pub start: f32,
}

/// The sound of the sentence `from..end` of the list (one sentence since v0.95).
pub struct Chunk {
    pub from: usize,
    pub end: usize,
    /// The speed it was made with: one made ahead is made again when the user has changed it.
    pub speed: f32,
    /// The clicked byte the sound starts from; None for a whole sentence.
    pub word: Option<usize>,
    /// Where each sentence ends, in seconds of `samples`: tells which one is heard.
    marks: Vec<f32>,
    pub samples: Vec<f32>,
    /// The words of the call in the order they are said; empty when the model gave no lengths.
    pub words: Vec<Timed>,
    /// Silence after the sound.
    pub pause: Duration,
}

impl Chunk {
    pub fn length(&self) -> Duration {
        Duration::from_millis((self.samples.len() * 1000 / RATE) as u64)
    }

    /// The word said `seconds` after the sound began (html `ttsWordLoop`: it counts 20 ms early).
    pub fn word_at(&self, seconds: f32) -> Option<&Timed> {
        self.words.iter().rev().find(|w| w.start <= seconds + 0.02).or(self.words.first())
    }

    /// The sentence heard `seconds` after the sound began.
    pub fn heard(&self, seconds: f32) -> usize {
        let last = self.marks.len().saturating_sub(1);
        self.from + self.marks.iter().position(|&m| seconds < m).unwrap_or(last)
    }
}

/// What makes the sound: it lives on its own thread, so that the next call is ready when the one before ends.
pub struct Maker {
    pub session: Session,
    pub names: Names,
    pub phonemizer: Phonemizer,
    pub vocab: HashMap<String, Json>,
    pub voice: i64,
}

impl Maker {
    fn sounds(&mut self, text: &str) -> Vec<(char, i64)> {
        g2p::sounds(text, &self.phonemizer, &self.vocab, &mut self.names)
    }

    /// The sound of sentence `from`.
    pub fn make(&mut self, list: &[Sentence], from: usize, speed: f32) -> Result<Chunk, String> {
        let Some(&first) = list.get(from) else { return Err("no sentence to read".to_owned()) };
        if dots(&first.whole[first.from..first.to]) {
            // No sound, a pause like the end of a sentence (the pause of a call has the silence of its sound in it: `LEAD`, `TAIL`).
            let ms = pause(".", false, speed).as_millis() as usize + LEAD + TAIL;
            let samples = vec![0.0; RATE * ms / 1000];
            let marks = vec![samples.len() as f32 / RATE as f32];
            return Ok(Chunk { from, end: from + 1, speed, word: None, marks, samples, words: Vec::new(), pause: Duration::ZERO });
        }
        let found = clauses::split(first.block, first.whole, first.from, first.to);
        self.sentence(list, from, &found, 0, found[0].from, speed)
    }

    /// The call for a click on byte `byte` of the block of sentence `from`: the sound starts at the clicked word and goes to the end
    /// of that sentence.
    pub fn jump(&mut self, list: &[Sentence], from: usize, byte: usize, speed: f32) -> Result<Chunk, String> {
        let Some(&s) = list.get(from) else { return Err("no sentence to read".to_owned()) };
        let found = words::text_words(&s.whole[s.from..s.to]);
        let rel = byte.saturating_sub(s.from);
        // The clicked word: the one at the byte or after it, else the last one.
        let Some(&(a, _)) = found.iter().find(|&&(_, b)| b > rel).or(found.last()) else {
            let mut chunk = self.make(list, from, speed)?;
            chunk.word = Some(byte);
            return Ok(chunk);
        };
        let target = s.from + a;
        let parts = clauses::split(s.block, s.whole, s.from, s.to);
        let k = parts.iter().position(|c| target < c.to).unwrap_or(parts.len() - 1);
        let mut chunk = self.sentence(list, from, &parts, k, target.max(parts[k].from), speed)?;
        chunk.word = Some(byte);
        Ok(chunk)
    }

    /// The sound of sentence `from`, clause by clause from clause `first` on, with the silence of each clause after it. `target`: the
    /// byte where the sound of clause `first` starts.
    fn sentence<'a>(&mut self, list: &[Sentence<'a>], from: usize, parts: &[Clause<'a>], first: usize, target: usize, speed: f32) -> Result<Chunk, String> {
        let s = list[from];
        let mut samples: Vec<f32> = Vec::new();
        let mut words: Vec<Timed> = Vec::new();
        for (k, c) in parts.iter().enumerate().skip(first) {
            let before = clauses::context(list, from, parts, k);
            let (sound, timed) = self.speak(&before, c, if k == first { target } else { c.from }, speed)?;
            let shift = samples.len() as f32 / RATE as f32;
            words.extend(timed.into_iter().map(|w| Timed { start: w.start + shift, ..w }));
            samples.extend(sound);
            if k + 1 < parts.len() {
                samples.resize(samples.len() + (c.gap() * gap_scale(speed) * RATE as f32) as usize, 0.0);
            }
        }
        let end = from + 1;
        let paragraph_end = list.get(end).is_none_or(|n| n.block != s.block);
        let pause = pause(&s.whole[s.from..s.to], paragraph_end, speed);
        let marks = vec![samples.len() as f32 / RATE as f32];
        Ok(Chunk { from, end, speed, word: None, marks, samples, words, pause })
    }

    /// The sound of a clause that is too long for one call: its two halves, each made by `speak` again (a half may split once more),
    /// the sounds joined as they are. `trim` leaves `LEAD` and `TAIL` of quiet at each edge, so the join is a gap like a short comma
    /// (html `fitPieces`, `joinPieces`; `research.md` N15, N18). A `target` in the second half skips the first.
    fn speak_halves<'a>(&mut self, (first, second): (Clause<'a>, Clause<'a>), target: usize, speed: f32) -> Result<(Vec<f32>, Vec<Timed>), String> {
        let (mut samples, mut timed) = if target < second.from { self.speak(&[], &first, target.min(first.to), speed)? } else { (Vec::new(), Vec::new()) };
        let (sound, words) = self.speak(&[], &second, target.max(second.from), speed)?;
        let shift = samples.len() as f32 / RATE as f32;
        timed.extend(words.into_iter().map(|w| Timed { start: w.start + shift, ..w }));
        samples.extend(sound);
        Ok((samples, timed))
    }

    /// The sound and word times of clause `c` from byte `target` on. `before`: the clauses before it that are said in the same call, so
    /// that it does not start flat; their sound is cut away where it is quiet. When there is no quiet place (or no word times to find
    /// the clause by), the clause is made alone. A `target` inside the clause (a click) cuts at that word.
    fn speak<'a>(&mut self, before: &[Clause<'a>], c: &Clause<'a>, target: usize, speed: f32) -> Result<(Vec<f32>, Vec<Timed>), String> {
        // Too many phonemes for one call: the oldest clause before goes first.
        let mut lo = 0;
        let (sounds, ends) = loop {
            let mut text = String::new();
            let mut ends = Vec::new();
            let mut sounds = Vec::new();
            for p in before[lo..].iter().chain(std::iter::once(c)) {
                if !text.is_empty() {
                    // A part cut in the middle of a sentence has no mark: without one the next starts in the middle of it.
                    if !text.ends_with(['.', '!', '?', '\u{2026}', '"', '\'', ')', '\u{201D}', '\u{2019}']) {
                        text.push('.');
                    }
                    text.push(' ');
                }
                text.push_str(&p.spoken());
                sounds = self.sounds(&text);
                ends.push(sounds.len());
            }
            if sounds.len() <= FULL || lo >= before.len() {
                break (sounds, ends);
            }
            lo += 1;
        };
        if sounds.len() > g2p::MOST {
            // Only a clause alone can be this long (with context it is at most `FULL`): `pack` would cut its end away (R13).
            if let Some(halves) = c.halves() {
                return self.speak_halves(halves, target, speed);
            }
        }
        let before = &before[lo..];
        let parts: Vec<Sentence> = before
            .iter()
            .chain(std::iter::once(c))
            .map(|p| Sentence { block: p.block, whole: p.whole, from: p.from, to: p.to })
            .collect();
        let (mut samples, mut timed) = self.render(&parts, &sounds, &ends, speed)?;
        let inside = target > c.from;
        if before.is_empty() && !inside {
            return Ok((samples, timed));
        }
        // The first word of the clause, or the clicked one.
        let Some(k) = timed.iter().position(|w| w.block == c.block && w.from >= target) else {
            // No word times: the clause alone, from the clicked word on (html `ttsSentences`).
            let rest = Clause { from: target, ..*c };
            return if before.is_empty() { self.speak(&[], &rest, target, speed) } else { self.speak(&[], c, target, speed) };
        };
        let start = timed[k].start;
        let place = quiet_cut(&samples, start + AHEAD).or_else(|| inside.then(|| ((start - CUT_LEAD).max(0.0) * RATE as f32) as usize));
        let Some(place) = place else { return self.speak(&[], c, target, speed) };
        let place = place.min(samples.len());
        samples.drain(..place);
        let n = (RATE * FADE / 1000).min(samples.len());
        for (i, v) in samples.iter_mut().take(n).enumerate() {
            *v *= i as f32 / n as f32;
        }
        timed.drain(..k);
        let gone = place as f32 / RATE as f32;
        for w in &mut timed {
            w.start = (w.start - gone).max(0.0);
        }
        Ok((samples, timed))
    }

    /// The sound of the clauses `parts`, whose phonemes are `sounds`, and when each word starts. `ends`: the phonemes up to the end of
    /// each part.
    fn render(&mut self, parts: &[Sentence], sounds: &[(char, i64)], ends: &[usize], speed: f32) -> Result<(Vec<f32>, Vec<Timed>), String> {
        let ids = g2p::pack(sounds);
        if ids.len() <= 2 {
            return Ok((Vec::new(), Vec::new()));
        }
        // The phonemes of the call: `pack` may cut a long sentence.
        let kept = ids.len() - 2;
        let (wave, frames) = synthesize(&mut self.session, ids, self.voice, speed)?;
        let (cut, start) = trim(&wave);
        let samples = fade(cut);
        let seconds = samples.len() as f32 / RATE as f32;
        let offset = start as f32 / RATE as f32;
        let at = if frames.len() == kept + 2 { starts(&frames) } else { Vec::new() };
        let mut timed = Vec::new();
        if !at.is_empty() {
            for (k, s) in parts.iter().enumerate() {
                let lo = if k == 0 { 0 } else { ends[k - 1] };
                let lo = lo.min(kept);
                let hi = ends[k].min(kept).max(lo);
                let text = &s.whole[s.from..s.to];
                let ps: Vec<char> = sounds[lo..hi].iter().map(|(c, _)| *c).collect();
                let found = words::text_words(text);
                if found.is_empty() || ps.is_empty() {
                    continue;
                }
                let n = found.len();
                let (mut counts, mut lens) = (vec![1usize; n], vec![1usize; n]);
                if words::runs(&ps, lo).len() != n {
                    // Each word on its own tells how many runs and letters it makes.
                    counts.clear();
                    lens.clear();
                    for &(a, b) in &found {
                        let own: Vec<char> = self.sounds(&text[a..b]).into_iter().map(|(c, _)| c).collect();
                        let r = words::runs(&own, 0);
                        counts.push(r.len());
                        lens.push(r.iter().map(|x| x.len).sum());
                    }
                }
                let times = words::times(&ps, lo, &at, &counts, &lens);
                for (&(a, b), t) in found.iter().zip(times) {
                    timed.push(Timed { block: s.block, from: s.from + a, to: s.from + b, start: (t.0 - offset).clamp(0.0, seconds) });
                }
            }
        }
        Ok((samples, timed))
    }
}

/// Cuts a block at sentence ends; a long sentence also at a comma, a dash or a place for a breath. Every part is kept.
pub fn cut(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut end_mark) = (0, false);
    for (i, ch) in text.char_indices() {
        let long = i - start;
        if ch.is_whitespace() {
            if (end_mark && !abbreviation(&text[..i], &text[i..])) || (long > 150 && text[..i].ends_with([',', ';', ':', '\u{2014}', '\u{2013}'])) {
                out.push(&text[start..i]);
                start = i;
            } else if long > 250 {
                // No mark to cut at: a place for a breath, not just the first space (`breaks.rs`).
                let at = crate::breaks::best_cut(text, start, i);
                out.push(&text[start..at]);
                start = at;
            }
        }
        // A closing quote or bracket keeps the sentence end before it.
        end_mark = matches!(ch, '.' | '!' | '?' | '\u{2026}') || (end_mark && matches!(ch, '"' | '\'' | ')' | '\u{201D}' | '\u{2019}'));
    }
    out.push(&text[start..]);
    out
}

/// Titles and the like that end in a full stop inside a sentence (`Mr.`, `Dr.`).
const TITLES: [&str; 17] = ["mr", "mrs", "ms", "dr", "prof", "st", "mt", "jr", "sr", "gen", "col", "capt", "lt", "sgt", "rev", "hon", "vs"];

/// Capital words that open a sentence far more often than they follow an abbreviation inside one: after an abbreviation they are a
/// sentence start (Punkt, Kiss and Strunk 2006, "abbreviation + frequent sentence starter"; `research.md` N28). Own list, lower case.
const STARTERS: &[&str] = &[
    "the", "a", "an", "he", "she", "it", "they", "we", "i", "you", "this", "that", "these", "those", "there", "here", "his", "her", "their", "our",
    "my", "its", "your", "in", "on", "at", "by", "for", "from", "with", "without", "but", "and", "or", "so", "yet", "if", "when", "while", "as",
    "after", "before", "then", "now", "one", "some", "many", "most", "all", "no", "not", "what", "who", "why", "how", "where", "which", "once",
    "because", "although", "though", "however", "perhaps", "maybe", "today", "yesterday", "later", "yes", "will", "would", "can", "could",
];

/// Words that name a kind of thing and take a capital letter as its name: `Room B.`, `Plan B.`, `Vitamin C.`. A lone capital after one
/// of them is a label, not an initial, so its full stop can end the sentence (`Room B. Tom came in.`).
const LABELS: &[&str] = &[
    "room", "plan", "option", "chapter", "part", "section", "type", "vitamin", "hepatitis", "grade", "class", "group", "team", "exhibit", "appendix",
    "level", "phase", "step", "act", "scene", "unit", "gate", "ward", "zone", "block", "wing", "building", "platform", "figure", "table", "item",
    "case", "category", "tier", "annex", "stage", "route",
];

/// The text before a white space ends in an abbreviation, so the full stop is not a sentence end: a title (`Mr.`), or letters with
/// full stops (`U.S.`, `e.g.`) when the next word starts in lower case (`the U.S. and the U.K. agreed`). Before a capital: initials in a
/// row (`J. R. R. Tolkien`), and an initial or letters with full stops before a capital word that does not open sentences (`J. Smith`,
/// `the U.S. Army`); not before `The`, `He`, ... (`in the U.S. The`), and not `I.`. A full stop wrongly kept costs less than one cut in
/// the middle of a name: the model still says the stop it sees.
pub fn abbreviation(before: &str, after: &str) -> bool {
    let from = before.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(k, c)| k + c.len_utf8());
    let word = before[from..].trim_start_matches(['"', '\'', '(', '[', '\u{201C}', '\u{2018}']).trim_end_matches(['"', '\'', ')', ']', '\u{201D}', '\u{2019}']);
    let Some(body) = word.strip_suffix('.') else { return false };
    if TITLES.contains(&body.to_lowercase().as_str()) || crate::abbr::keeps(body, after.trim_start().chars().next()) {
        return true;
    }
    let parts: Vec<&str> = body.split('.').collect();
    if !parts.iter().all(|p| p.chars().count() == 1 && p.chars().all(char::is_alphabetic)) {
        return false;
    }
    let token = after.split_whitespace().next().unwrap_or("").trim_start_matches(['"', '\'', '(', '[', '\u{201C}', '\u{2018}']);
    let Some(next) = token.chars().next() else { return false };
    if next.is_lowercase() {
        return parts.len() >= 2;
    }
    // A capital follows: `U.S.`, `e.g.` (letters with full stops), or one capital letter alone that is not `I`.
    let initial = parts.len() == 1 && body.chars().all(char::is_uppercase) && body != "I";
    // `Room B. Tom`: after a word of `LABELS` the capital is a name of a thing, not an initial.
    if initial && before[..from].split_whitespace().next_back().is_some_and(|w| LABELS.contains(&w.trim_matches(|c: char| !c.is_alphabetic()).to_lowercase().as_str())) {
        return false;
    }
    if !next.is_uppercase() || !(parts.len() >= 2 || initial) {
        return false;
    }
    let word: String = token.chars().take_while(|c| c.is_alphabetic()).collect();
    // Another initial: `J. R. R.`.
    if word.chars().count() == 1 && token[word.len()..].starts_with('.') {
        return true;
    }
    !STARTERS.contains(&word.to_lowercase().as_str())
}

/// The sentences of a block: `cut` without the parts that have no letter or digit, except a part of only full stops (`......`).
pub fn sentences(text: &str) -> Vec<&str> {
    let mut out = cut(text);
    out.retain(|s| s.chars().any(char::is_alphanumeric) || dots(s));
    out
}

/// A part of only full stops: two or more, or `…`.
fn dots(text: &str) -> bool {
    let t = text.trim();
    t.chars().all(|c| c == '.' || c == '\u{2026}') && (t.chars().count() >= 2 || t.contains('\u{2026}'))
}

/// The silence after a call, by how its text ends. Placeholder values until the user has listened.
fn pause(text: &str, paragraph_end: bool, speed: f32) -> Duration {
    let mark = text.trim_end().trim_end_matches(['"', '\'', ')', ']', '\u{201D}', '\u{2019}']).chars().last();
    // A short sentence (`Yes.`) is followed by less silence, a long one by more (user 2026-12-15, `research.md` N27: the model's own
    // silence after a sentence grows with its length, 540 ms after one word, 750 ms after 30 words).
    let words = text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count();
    let whole: usize = match mark {
        Some('!') if !paragraph_end => 450,
        Some('.' | '?' | '\u{2026}') if !paragraph_end => match words {
            1..=4 => 380,
            25.. => 620,
            _ => 520,
        },
        _ if paragraph_end => 800,
        // A comma or a dash, or a long sentence cut in the middle (`cut`): the breath of a comma.
        _ => 330,
    };
    // The sound has silence at both ends already; only what is added to it follows the speed.
    Duration::from_secs_f32(whole.saturating_sub(LEAD + TAIL) as f32 / 1000.0 * gap_scale(speed))
}

/// How the silence added between clauses and sentences follows the speed: the model's own silences are 680 ms at the end of a
/// sentence at speed 0.8, 540 at 1.0 and 440 at 1.25 (`research.md` N27), so 1 / speed, within 0.6 - 1.6.
fn gap_scale(speed: f32) -> f32 {
    (1.0 / speed.max(0.1)).clamp(0.6, 1.6)
}

/// The sound of one call and the model's token lengths in frames (empty when the model gives none).
fn synthesize(session: &mut Session, input: Vec<i64>, voice: i64, speed: f32) -> Result<(Vec<f32>, Vec<f32>), String> {
    let ids = Tensor::from_array(([1usize, input.len()], input)).map_err(|e| e.to_string())?;
    let speed = Tensor::from_array(([1usize], vec![speed])).map_err(|e| e.to_string())?;
    let voice = Tensor::from_array(([1usize], vec![voice])).map_err(|e| e.to_string())?;
    let out = session.run(ort::inputs!["input_ids" => ids, "speed" => speed, "voice" => voice]).map_err(|e| e.to_string())?;
    let (_, wave) = out["waveform"].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
    let frames = out.get(DURATIONS).and_then(|v| v.try_extract_tensor::<f32>().ok()).map(|(_, f)| f.to_vec()).unwrap_or_default();
    Ok((wave.to_vec(), frames))
}

/// Seconds where each token of the call starts, one more than the tokens: the end of the last one (html `frameStarts`). Empty
/// when a length is not a number.
fn starts(frames: &[f32]) -> Vec<f32> {
    if frames.iter().any(|f| !f.is_finite() || *f < 0.0) {
        return Vec::new();
    }
    let mut at = Vec::with_capacity(frames.len() + 1);
    let mut sum = 0.0f32;
    at.push(0.0);
    for f in frames {
        sum += f.round() * FRAME;
        at.push(sum);
    }
    at.into_iter().map(|t| (t - AHEAD).max(0.0)).collect()
}

/// Cuts the model's own silence, keeping `LEAD` before the first sound and `TAIL` after the last. Also: where the cut part starts.
fn trim(wave: &[f32]) -> (&[f32], usize) {
    let loud = |s: &f32| s.abs() >= 0.01;
    let (Some(first), Some(last)) = (wave.iter().position(loud), wave.iter().rposition(loud)) else { return (wave, 0) };
    let start = first.saturating_sub(RATE * LEAD / 1000);
    let end = (last + 1 + RATE * TAIL / 1000).min(wave.len());
    (&wave[start..end], start)
}

/// Where the sound before second `t` can be cut away: the middle of the last stretch of at least `QUIET_RUN` windows of 10 ms in the
/// `LOOK` seconds before `t` whose rms is below `QUIET_RMS`. None when there is no such stretch, or when a window louder than
/// `QUIET_AFTER` lies between that stretch and the start of the word (`t` is `AHEAD` after it).
fn quiet_cut(samples: &[f32], t: f32) -> Option<usize> {
    let window = RATE * 10 / 1000;
    if window == 0 {
        return None;
    }
    let hi = ((t.max(0.0) * RATE as f32) as usize).min(samples.len());
    let lo = hi.saturating_sub((LOOK * RATE as f32) as usize);
    let (mut best, mut run, mut first, mut after) = (None, 0usize, 0usize, 0usize);
    let mut k = lo;
    while k + window <= hi {
        let rms = (samples[k..k + window].iter().map(|s| s * s).sum::<f32>() / window as f32).sqrt();
        if rms < QUIET_RMS {
            if run == 0 {
                first = k;
            }
            run += 1;
            if run >= QUIET_RUN {
                best = Some(first + run * window / 2);
                after = k + window;
            }
        } else {
            run = 0;
        }
        k += window;
    }
    // The word starts `AHEAD` before `t`.
    let word = hi.saturating_sub((AHEAD * RATE as f32) as usize);
    let mut j = after;
    while best.is_some() && j + window <= word {
        let rms = (samples[j..j + window].iter().map(|s| s * s).sum::<f32>() / window as f32).sqrt();
        if rms >= QUIET_AFTER {
            return None;
        }
        j += window;
    }
    best
}

/// The sound with a short fade in and out.
fn fade(wave: &[f32]) -> Vec<f32> {
    let mut out = wave.to_vec();
    let n = (RATE * FADE / 1000).min(out.len() / 2);
    let len = out.len();
    for i in 0..n {
        let gain = i as f32 / n as f32;
        out[i] *= gain;
        out[len - 1 - i] *= gain;
    }
    out
}
