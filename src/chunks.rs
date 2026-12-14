//! Read aloud: the sentences of the text, put together into calls of the model, the sound of one call and the pause after it
//! (`design.md` D3). A call with several sentences reads more lively than one sentence alone.

use std::collections::HashMap;
use std::time::Duration;

use ort::session::Session;
use ort::value::Tensor;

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

/// Phonemes that one call is filled up to. A single sentence may be longer (`g2p::pack` cuts it).
const FULL: usize = 380;
/// A sentence with fewer phonemes is not left alone at the end of a paragraph.
const SHORT: usize = 80;
/// Silence that `trim` keeps before the first sound and after the last, in milliseconds.
const LEAD: usize = 40;
const TAIL: usize = 120;
/// Extra silence the call gets inside, seconds, by the mark that ends the part. The model's own stop at a mark is short.
/// Placeholder values until the user has listened.
const ELLIPSIS: f32 = 0.55;
/// Width in ms of the window that looks for the quietest moment of a stop.
const QUIET: usize = 10;
fn gap(mark: char) -> f32 {
    match mark {
        '.' | '!' | '?' | '\u{2026}' => 0.30,
        ';' | ':' => 0.22,
        '\u{2014}' | '\u{2013}' => 0.18,
        ',' => 0.25,
        _ => 0.0,
    }
}
/// Sentences before a clicked one that are made with it, so that it does not start flat.
const CONTEXT: usize = 2;
/// Seconds kept before a clicked word when the sound ahead of it is cut away.
const CUT_LEAD: f32 = 0.03;
/// The fade at the two cut edges, in milliseconds: a cut in the middle of a wave clicks.
const FADE: usize = 5;
/// The fade in after an added silence, in milliseconds.
const JOIN: usize = 10;
/// The fade out before an added silence, in milliseconds: the end of `hill`, `one`, `miss` rings on into the stop, a short fade
/// is heard as a hard stop (`t`, `th`). A longer one lets the word die away.
const OUT: usize = 40;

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

/// The sound of the sentences `from..end` of the list, all of one paragraph.
pub struct Chunk {
    pub from: usize,
    pub end: usize,
    /// The speed it was made with: one made ahead is made again when the user has changed it.
    pub speed: f32,
    /// The clicked byte the call starts from; None for a call of whole sentences.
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

    /// The call that starts at sentence `from`: as many whole sentences of its paragraph as fit.
    pub fn make(&mut self, list: &[Sentence], from: usize, speed: f32) -> Result<Chunk, String> {
        let Some(&first) = list.get(from) else { return Err("no sentence to read".to_owned()) };
        let same = |s: &&Sentence| s.block == first.block;
        if dots(&first.whole[first.from..first.to]) {
            // No sound, a pause like the end of a sentence (the pause of a call has the silence of its sound in it: `LEAD`, `TAIL`).
            let ms = pause(".", false).as_millis() as usize + LEAD + TAIL;
            let samples = vec![0.0; RATE * ms / 1000];
            let marks = vec![samples.len() as f32 / RATE as f32];
            return Ok(Chunk { from, end: from + 1, speed, word: None, marks, samples, words: Vec::new(), pause: Duration::ZERO });
        }
        let mut end = from + 1;
        let mut sounds = self.sounds(&first.whole[first.from..first.to]);
        let mut ends = vec![sounds.len()];
        while let Some(s) = list.get(end).filter(same) {
            let more = self.sounds(&first.whole[first.from..s.to]);
            if more.len() > FULL {
                break;
            }
            sounds = more;
            ends.push(sounds.len());
            end += 1;
        }
        // One short sentence left for a call of its own would read flat: it takes the last one of this call with it.
        if end - from > 2 && list.get(end + 1).filter(same).is_none() {
            if let Some(s) = list.get(end).filter(same) {
                if self.sounds(&first.whole[s.from..s.to]).len() < SHORT {
                    end -= 1;
                    ends.pop();
                    sounds = self.sounds(&first.whole[first.from..list[end - 1].to]);
                }
            }
        }
        let (samples, marks, words) = self.render(&list[from..end], &sounds, &ends, speed)?;
        let paragraph_end = list.get(end).filter(same).is_none();
        let pause = pause(&first.whole[first.from..list[end - 1].to], paragraph_end);
        Ok(Chunk { from, end, speed, word: None, marks, samples, words, pause })
    }

    /// The call for a click on byte `byte` of the block of sentence `from`: the sentences before it are made with it, then the
    /// sound ahead of the clicked word is cut away. It plays to the end of that sentence.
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
        let mut lo = from.saturating_sub(CONTEXT);
        // Too many phonemes for one call: the oldest sentence goes first.
        let (sounds, ends) = loop {
            let mut text = String::new();
            let mut ends = Vec::new();
            let mut sounds = Vec::new();
            for p in &list[lo..=from] {
                if !text.is_empty() {
                    // A heading has no full stop: without one the next sentence starts in the middle of it (`In` reads as a name).
                    if !text.ends_with(['.', '!', '?', '\u{2026}', '"', '\'', ')', '\u{201D}', '\u{2019}']) {
                        text.push('.');
                    }
                    text.push(' ');
                }
                text.push_str(p.whole[p.from..p.to].trim());
                sounds = self.sounds(&text);
                ends.push(sounds.len());
            }
            if sounds.len() <= FULL || lo == from {
                break (sounds, ends);
            }
            lo += 1;
        };
        // The words are timed against the text of each sentence without the white space around it, as it was said.
        let parts: Vec<Sentence> = list[lo..=from]
            .iter()
            .map(|p| {
                let text = &p.whole[p.from..p.to];
                let start = p.from + (text.len() - text.trim_start().len());
                Sentence { from: start, to: start + text.trim().len(), ..*p }
            })
            .collect();
        let (mut samples, _, mut timed) = self.render(&parts, &sounds, &ends, speed)?;
        match timed.iter().position(|w| w.block == s.block && w.from == target) {
            Some(k) => {
                let cut = (((timed[k].start - CUT_LEAD).max(0.0) * RATE as f32) as usize).min(samples.len());
                samples.drain(..cut);
                let n = (RATE * FADE / 1000).min(samples.len());
                for (i, v) in samples.iter_mut().take(n).enumerate() {
                    *v *= i as f32 / n as f32;
                }
                timed.drain(..k);
                let gone = cut as f32 / RATE as f32;
                for w in &mut timed {
                    w.start = (w.start - gone).max(0.0);
                }
            }
            // No word times from the model: the sentence from the clicked word, on its own (html `ttsSentences`).
            None => {
                let rest = Sentence { from: target, ..s };
                let sounds = self.sounds(&s.whole[target..s.to]);
                let ends = [sounds.len()];
                (samples, _, timed) = self.render(&[rest], &sounds, &ends, speed)?;
            }
        }
        let end = from + 1;
        let paragraph_end = list.get(end).is_none_or(|n| n.block != s.block);
        let pause = pause(&s.whole[s.from..s.to], paragraph_end);
        let marks = vec![samples.len() as f32 / RATE as f32];
        Ok(Chunk { from, end, speed, word: Some(byte), marks, samples, words: timed, pause })
    }

    /// The sound of the sentences `parts`, whose phonemes are `sounds`, with where each one ends and when each word starts.
    /// `ends`: the phonemes up to the end of each sentence.
    fn render(&mut self, parts: &[Sentence], sounds: &[(char, i64)], ends: &[usize], speed: f32) -> Result<(Vec<f32>, Vec<f32>, Vec<Timed>), String> {
        let total = sounds.len().max(1) as f32;
        let ids = g2p::pack(sounds);
        let made = if ids.len() > 2 {
            // The phonemes of the call: `pack` may cut a long sentence.
            let kept = ids.len() - 2;
            let (wave, frames) = synthesize(&mut self.session, ids, self.voice, speed)?;
            let (cut, start) = trim(&wave);
            let samples = fade(cut);
            let seconds = samples.len() as f32 / RATE as f32;
            let offset = start as f32 / RATE as f32;
            // Token `e` is the last phoneme of a sentence that ends after `e` phonemes: its sound ends where token `e + 1` starts.
            let at = if frames.len() == kept + 2 { starts(&frames) } else { Vec::new() };
            let marks: Vec<f32> = ends
                .iter()
                .map(|&e| match at.get(e.min(kept) + 1) {
                    Some(t) => (t - offset).clamp(0.0, seconds),
                    // No lengths from the model: by the share of the phonemes.
                    None => e as f32 / total * seconds,
                })
                .collect();
            let mut timed = Vec::new();
            if !at.is_empty() {
                for (k, s) in parts.iter().enumerate() {
                    let lo = if k == 0 { 0 } else { ends[k - 1] };
                    let (lo, hi) = (lo.min(kept), ends[k].min(kept));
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
            // Silence to add at the stops of the text: (second in the call, length in seconds). Only when the sound is the whole text.
            let gaps = if !at.is_empty() && kept == sounds.len() { stops(sounds, &at, offset, seconds, &samples) } else { Vec::new() };
            let (samples, marks, timed) = widen(samples, marks, timed, gaps);
            (samples, marks, timed)
        } else {
            (Vec::new(), vec![0.0; ends.len()], Vec::new())
        };
        Ok(made)
    }
}

/// Cuts a block at sentence ends; a long sentence also at a comma, a dash or a space. Every part is kept.
pub fn cut(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut end_mark) = (0, false);
    for (i, ch) in text.char_indices() {
        let long = i - start;
        if ch.is_whitespace() && ((end_mark && !abbreviation(&text[..i], &text[i..])) || long > 250 || (long > 150 && text[..i].ends_with([',', ';', ':', '\u{2014}', '\u{2013}']))) {
            out.push(&text[start..i]);
            start = i;
        }
        // A closing quote or bracket keeps the sentence end before it.
        end_mark = matches!(ch, '.' | '!' | '?' | '\u{2026}') || (end_mark && matches!(ch, '"' | '\'' | ')' | '\u{201D}' | '\u{2019}'));
    }
    out.push(&text[start..]);
    out
}

/// Titles and the like that end in a full stop inside a sentence (`Mr.`, `Dr.`).
const TITLES: [&str; 17] = ["mr", "mrs", "ms", "dr", "prof", "st", "mt", "jr", "sr", "gen", "col", "capt", "lt", "sgt", "rev", "hon", "vs"];

/// The text before a white space ends in an abbreviation, so the full stop is not a sentence end: a title (`Mr.`), or letters with
/// full stops (`U.S.`, `e.g.`) when the next word starts in lower case (`the U.S. and the U.K. agreed`).
fn abbreviation(before: &str, after: &str) -> bool {
    let from = before.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(k, c)| k + c.len_utf8());
    let word = before[from..].trim_start_matches(['"', '\'', '(', '[', '\u{201C}', '\u{2018}']).trim_end_matches(['"', '\'', ')', ']', '\u{201D}', '\u{2019}']);
    let Some(body) = word.strip_suffix('.') else { return false };
    if TITLES.contains(&body.to_lowercase().as_str()) || crate::abbr::keeps(body, after.trim_start().chars().next()) {
        return true;
    }
    let parts: Vec<&str> = body.split('.').collect();
    parts.len() >= 2
        && parts.iter().all(|p| p.chars().count() == 1 && p.chars().all(char::is_alphabetic))
        && after.trim_start().chars().next().is_some_and(char::is_lowercase)
}

/// The sentences of a block: `cut` without the parts that have no letter, except a part of only full stops (`......`).
pub fn sentences(text: &str) -> Vec<&str> {
    let mut out = cut(text);
    out.retain(|s| s.chars().any(char::is_alphabetic) || dots(s));
    out
}

/// A part of only full stops: two or more, or `…`.
fn dots(text: &str) -> bool {
    let t = text.trim();
    t.chars().all(|c| c == '.' || c == '\u{2026}') && (t.chars().count() >= 2 || t.contains('\u{2026}'))
}

/// The silence after a call, by how its text ends. Placeholder values until the user has listened.
fn pause(text: &str, paragraph_end: bool) -> Duration {
    let mark = text.trim_end().trim_end_matches(['"', '\'', ')', ']', '\u{201D}', '\u{2019}']).chars().last();
    let whole: usize = match mark {
        Some('!') if !paragraph_end => 450,
        Some('.' | '?' | '\u{2026}') if !paragraph_end => 520,
        _ if paragraph_end => 800,
        Some(',' | ';' | ':' | '\u{2014}' | '\u{2013}') => 330,
        // Cut in the middle of a sentence.
        _ => 0,
    };
    // The sound has silence at both ends already.
    Duration::from_millis(whole.saturating_sub(LEAD + TAIL) as u64)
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

/// Where silence goes: in the middle of the model's own stop at each run of marks (`.` `,` `;` `:` `!` `?` `…` a dash), found by the
/// phonemes, so that no word is cut. A run with `…` or two full stops gets `ELLIPSIS`, else the longest of its marks. The run at the end of the call
/// is left to the pause after the call. Token `j` of the sounds is token `j + 1` of the call (the pad comes first) and sounds from
/// `at[j + 1]` to `at[j + 2]`. The silence goes at the quietest moment of that token and the spaces beside it (`quietest`).
fn stops(sounds: &[(char, i64)], at: &[f32], offset: f32, seconds: f32, samples: &[f32]) -> Vec<(f32, f32)> {
    let mark = |c: char| matches!(c, ',' | ';' | ':' | '.' | '!' | '?' | '\u{2026}' | '\u{2014}' | '\u{2013}');
    let mut out = Vec::new();
    let mut j = 0;
    while j < sounds.len() {
        if !mark(sounds[j].0) {
            j += 1;
            continue;
        }
        let mut end = j;
        while end + 1 < sounds.len() && mark(sounds[end + 1].0) {
            end += 1;
        }
        let last = sounds[end + 1..].iter().all(|s| matches!(s.0, ' ' | '"' | '\'' | '\u{201C}' | '\u{201D}' | '\u{2018}' | '\u{2019}'));
        if !last {
            let run = &sounds[j..=end];
            let dots = run.iter().filter(|s| s.0 == '.').count();
            let length = if dots >= 2 || run.iter().any(|s| s.0 == '\u{2026}') { ELLIPSIS } else { run.iter().map(|s| gap(s.0)).fold(0.0, f32::max) };
            let space = |k: usize| sounds.get(k).is_some_and(|s| s.0 == ' ');
            // A space beside the run belongs to its stop: the model gives a mark one frame, and a lone `…` (`then … silence`) has no
            // quiet moment of its own, the space next to it has.
            let lo = if j > 0 && space(j - 1) { j } else { j + 1 };
            let hi = if space(end + 1) { end + 3 } else { end + 2 };
            if let (Some(&from), Some(&to)) = (at.get(lo), at.get(hi)) {
                if length > 0.0 {
                    // `starts` took `AHEAD` off for the highlight: the silence needs the true places, else it lands in the word before.
                    let (from, to) = (((from + AHEAD) - offset).clamp(0.0, seconds), ((to + AHEAD) - offset).clamp(0.0, seconds));
                    out.push((quietest(samples, from, to), length));
                }
            }
        }
        j = end + 1;
    }
    out
}

/// The quietest moment between seconds `from` and `to`: the middle of the `QUIET` ms window with the least sound in it. The model's own
/// stop is not always silent, and a cut in the sound of the word before is heard. The middle of the span when it is shorter than the window.
fn quietest(samples: &[f32], from: f32, to: f32) -> f32 {
    let rate = RATE as f32;
    let window = RATE * QUIET / 1000;
    let middle = (from + to) / 2.0;
    let (a, b) = ((from * rate) as usize, ((to * rate) as usize).min(samples.len()));
    if window == 0 || b < a + window {
        return middle;
    }
    let mut best = (f32::MAX, middle);
    let mut k = a;
    while k + window <= b {
        let energy: f32 = samples[k..k + window].iter().map(|s| s.abs()).sum();
        let centre = (k + window / 2) as f32 / rate;
        if energy < best.0 || (energy == best.0 && (centre - middle).abs() < (best.1 - middle).abs()) {
            best = (energy, centre);
        }
        k += window / 2;
    }
    best.1
}

/// The sound with silence put in at the given seconds. Marks (ends of sentences) and word starts move with it: a word that starts
/// at the place of a gap comes after it, a mark after the place moves with it.
fn widen(samples: Vec<f32>, mut marks: Vec<f32>, mut timed: Vec<Timed>, mut gaps: Vec<(f32, f32)>) -> (Vec<f32>, Vec<f32>, Vec<Timed>) {
    if gaps.is_empty() {
        return (samples, marks, timed);
    }
    gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::with_capacity(samples.len() + (gaps.iter().map(|g| g.1).sum::<f32>() * RATE as f32) as usize);
    let mut done = 0usize;
    for &(at, length) in &gaps {
        let to = ((at.max(0.0) * RATE as f32) as usize).clamp(done, samples.len());
        let part = out.len();
        out.extend_from_slice(&samples[done..to]);
        soften(&mut out[part..], done > 0, true);
        out.resize(out.len() + (length * RATE as f32) as usize, 0.0);
        done = to;
    }
    let part = out.len();
    out.extend_from_slice(&samples[done..]);
    soften(&mut out[part..], done > 0, false);
    let moved = |t: f32, tie: bool| t + gaps.iter().filter(|g| if tie { g.0 <= t } else { g.0 < t }).map(|g| g.1).sum::<f32>();
    for m in &mut marks {
        *m = moved(*m, false);
    }
    for w in &mut timed {
        w.start = moved(w.start, true);
    }
    (out, marks, timed)
}

/// Fades a piece of sound in (`JOIN`), out (`OUT`, a curve that is soft at both ends), or both, where silence was put next to it.
fn soften(part: &mut [f32], head: bool, tail: bool) {
    let len = part.len();
    if head {
        let n = (RATE * JOIN / 1000).min(len);
        for i in 0..n {
            part[i] *= i as f32 / n as f32;
        }
    }
    if tail {
        let n = (RATE * OUT / 1000).min(len);
        for i in 0..n {
            let gain = 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / n as f32).cos();
            part[len - 1 - i] *= gain;
        }
    }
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
