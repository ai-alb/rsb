//! Words that neither dictionary has, mostly names: Paradee's own G2P model (`g2p.onnx`) reads the word letter by letter and
//! writes its sounds (html `ParadeeG2P.model`, 675-711, and `englishFallback`, 1426-1450). `g2p.json` holds the letter table
//! (`vocab.in`), the model's output symbols (`vocab.out`) and the British words it gets wrong or knows best (`lexicon`).

use std::collections::HashMap;
use std::path::Path;

use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;

use crate::g2p::{self, Json};

/// Letters of one word that the model reads (html `MAX_WORD`).
const LETTERS: usize = 60;
/// Output steps of the model for each input symbol (html: "each letter has 3 output steps").
const STEPS: usize = 3;

pub struct Names {
    session: Session,
    /// Letter or tag to its number.
    input: HashMap<String, i64>,
    /// Number to the sound the model writes for it.
    output: Vec<String>,
    /// The word list: a word here skips the model.
    words: HashMap<String, String>,
    /// Words the model has read already.
    said: HashMap<String, String>,
}

impl Names {
    pub fn load(env: &Environment, model: &Path, json: &str) -> Result<Names, String> {
        let Json::Obj(mut data) = g2p::read(json) else { return Err("g2p.json is not readable".to_owned()) };
        let Some(Json::Obj(mut vocab)) = data.remove("vocab") else { return Err("g2p.json has no vocab".to_owned()) };
        let (Some(Json::Arr(letters)), Some(Json::Arr(sounds))) = (vocab.remove("in"), vocab.remove("out")) else {
            return Err("g2p.json has no vocab in / out".to_owned());
        };
        let input = letters
            .into_iter()
            .enumerate()
            .filter_map(|(i, v)| if let Json::Str(s) = v { Some((s, i as i64)) } else { None })
            .collect();
        let output = sounds.into_iter().map(|v| if let Json::Str(s) = v { s } else { String::new() }).collect();
        let mut words = HashMap::new();
        if let Some(Json::Obj(mut lexicon)) = data.remove("lexicon") {
            if let Some(Json::Obj(mut british)) = lexicon.remove("en-gb") {
                if let Some(Json::Obj(list)) = british.remove("w") {
                    words.extend(list.into_iter().filter_map(|(w, v)| if let Json::Str(s) = v { Some((w, s)) } else { None }));
                }
            }
        }
        let mut builder = Session::builder(env).map_err(|e| e.to_string())?;
        let session = builder.commit_from_file(model).map_err(|e| e.to_string())?;
        Ok(Names { session, input, output, words, said: HashMap::new() })
    }

    /// The sound of a word: from the word list, else from the model. `None` if the model cannot read it.
    pub fn say(&mut self, word: &str) -> Option<String> {
        if let Some(s) = self.words.get(word).or_else(|| self.said.get(word)) {
            return Some(s.clone());
        }
        let said = self.read(word)?;
        self.said.insert(word.to_owned(), said.clone());
        Some(said)
    }

    /// One word through the model, with a pause (`#`) on both sides, as html `englishFallback` gives it.
    fn read(&mut self, word: &str) -> Option<String> {
        let lower = word.to_lowercase();
        let row: Vec<i64> = {
            let id = |s: &str| self.input.get(s).or_else(|| self.input.get("<unk>")).copied();
            let letters = lower.chars().take(LETTERS).map(|c| id(&c.to_string()));
            [id("<en-gb>"), id("#"), id("<s1>")].into_iter().chain(letters).chain([id("<s2>"), id("#")]).collect::<Option<_>>()?
        };
        let len = row.len();
        let chars = Tensor::from_array(([1usize, len], row)).ok()?;
        let pad = Tensor::from_array(([1usize, len], vec![false; len])).ok()?;
        let out = self.session.run(ort::inputs!["chars" => chars, "pad" => pad]).ok()?;
        let best = out.get("best")?;
        // The best step of each position, as 64-bit or 32-bit numbers.
        let steps: Vec<i64> = match best.try_extract_tensor::<i64>() {
            Ok((_, data)) => data.to_vec(),
            Err(_) => best.try_extract_tensor::<i32>().ok()?.1.iter().map(|&k| i64::from(k)).collect(),
        };
        // CTC: a step that repeats the one before is one sound, 0 is a blank.
        let mut said = String::new();
        let mut before = 0;
        for &k in steps.iter().take(len * STEPS) {
            if k != before && k != 0 {
                said.push_str(self.output.get(usize::try_from(k).ok()?)?);
            }
            before = k;
        }
        Some(said)
    }
}
