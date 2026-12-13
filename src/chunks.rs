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

/// Phonemes that one call is filled up to. A single sentence may be longer (`g2p::pack` cuts it).
const FULL: usize = 380;
/// A sentence with fewer phonemes is not left alone at the end of a paragraph.
const SHORT: usize = 80;
/// Silence that `trim` keeps before the first sound and after the last, in milliseconds.
const LEAD: usize = 40;
const TAIL: usize = 120;
/// The fade at the two cut edges, in milliseconds: a cut in the middle of a wave clicks.
const FADE: usize = 5;

/// One sentence: its block, the text of the block and its bytes in that text.
#[derive(Clone, Copy)]
pub struct Sentence<'a> {
    pub block: usize,
    pub whole: &'a str,
    pub from: usize,
    pub to: usize,
}

/// The sound of the sentences `from..end` of the list, all of one paragraph.
pub struct Chunk {
    pub from: usize,
    pub end: usize,
    /// The speed it was made with: one made ahead is made again when the user has changed it.
    pub speed: f32,
    /// Where each sentence ends, as a share of the phonemes: tells about which one is heard.
    marks: Vec<f32>,
    pub samples: Vec<f32>,
    /// Silence after the sound.
    pub pause: Duration,
}

impl Chunk {
    pub fn length(&self) -> Duration {
        Duration::from_millis((self.samples.len() * 1000 / RATE) as u64)
    }

    /// The sentence heard after `share` of the sound. A guess by the share of phonemes, until there are word times.
    pub fn heard(&self, share: f32) -> usize {
        let last = self.marks.len().saturating_sub(1);
        self.from + self.marks.iter().position(|&m| share < m).unwrap_or(last)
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
        let total = sounds.len().max(1) as f32;
        let marks = ends.iter().map(|&e| e as f32 / total).collect();
        let ids = g2p::pack(&sounds);
        let samples = if ids.len() > 2 {
            let wave = synthesize(&mut self.session, ids, self.voice, speed)?;
            fade(trim(&wave))
        } else {
            Vec::new()
        };
        let paragraph_end = list.get(end).filter(same).is_none();
        let pause = pause(&first.whole[first.from..list[end - 1].to], paragraph_end);
        Ok(Chunk { from, end, speed, marks, samples, pause })
    }
}

/// Cuts a block at sentence ends; a long sentence also at a comma, a dash or a space.
pub fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut end_mark) = (0, false);
    for (i, ch) in text.char_indices() {
        let long = i - start;
        if ch.is_whitespace() && (end_mark || long > 250 || (long > 150 && text[..i].ends_with([',', ';', ':', '\u{2014}', '\u{2013}']))) {
            out.push(&text[start..i]);
            start = i;
        }
        // A closing quote or bracket keeps the sentence end before it.
        end_mark = matches!(ch, '.' | '!' | '?' | '\u{2026}') || (end_mark && matches!(ch, '"' | '\'' | ')' | '\u{201D}' | '\u{2019}'));
    }
    out.push(&text[start..]);
    out.retain(|s| s.chars().any(char::is_alphabetic));
    out
}

/// The silence after a call, by how its text ends. Placeholder values until the user has listened.
fn pause(text: &str, paragraph_end: bool) -> Duration {
    let mark = text.trim_end().trim_end_matches(['"', '\'', ')', ']', '\u{201D}', '\u{2019}']).chars().last();
    let whole: usize = match mark {
        Some('!') if !paragraph_end => 300,
        Some('.' | '?' | '\u{2026}') if !paragraph_end => 380,
        _ if paragraph_end => 600,
        Some(',' | ';' | ':' | '\u{2014}' | '\u{2013}') => 250,
        // Cut in the middle of a sentence.
        _ => 0,
    };
    // The sound has silence at both ends already.
    Duration::from_millis(whole.saturating_sub(LEAD + TAIL) as u64)
}

fn synthesize(session: &mut Session, input: Vec<i64>, voice: i64, speed: f32) -> Result<Vec<f32>, String> {
    let ids = Tensor::from_array(([1usize, input.len()], input)).map_err(|e| e.to_string())?;
    let speed = Tensor::from_array(([1usize], vec![speed])).map_err(|e| e.to_string())?;
    let voice = Tensor::from_array(([1usize], vec![voice])).map_err(|e| e.to_string())?;
    let out = session.run(ort::inputs!["input_ids" => ids, "speed" => speed, "voice" => voice]).map_err(|e| e.to_string())?;
    let (_, wave) = out["waveform"].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
    Ok(wave.to_vec())
}

/// Cuts the model's own silence, keeping `LEAD` before the first sound and `TAIL` after the last.
fn trim(wave: &[f32]) -> &[f32] {
    let loud = |s: &f32| s.abs() >= 0.01;
    let (Some(first), Some(last)) = (wave.iter().position(loud), wave.iter().rposition(loud)) else { return wave };
    let start = first.saturating_sub(RATE * LEAD / 1000);
    let end = (last + 1 + RATE * TAIL / 1000).min(wave.len());
    &wave[start..end]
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
