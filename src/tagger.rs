//! The tag of the ~800 words whose sound depends on it ("read", "live", "that"), guessed from the words around them: an averaged
//! perceptron learned from spaCy's tags (html `tagFeatures`, `tagOf`, 1255-1273 and 1365-1373). `en-tags.json` holds it.

use std::collections::{HashMap, HashSet};

use crate::g2p::{self, Json};
use crate::tokens::py_upper;

pub struct Tags {
    classes: Vec<String>,
    words: HashSet<String>,
    /// Feature to the weight it gives each class (class number, weight).
    weights: HashMap<String, Vec<(usize, f32)>>,
}

impl Tags {
    pub fn load(text: &str) -> Result<Tags, String> {
        let Json::Obj(mut data) = g2p::read(text) else { return Err("en-tags.json is not readable".to_owned()) };
        let strings = |v: Option<Json>| -> Vec<String> {
            match v {
                Some(Json::Arr(list)) => list.into_iter().filter_map(|x| if let Json::Str(s) = x { Some(s) } else { None }).collect(),
                _ => Vec::new(),
            }
        };
        let classes = strings(data.remove("classes"));
        let words = strings(data.remove("words")).into_iter().collect();
        let Some(Json::Obj(list)) = data.remove("weights") else { return Err("en-tags.json has no weights".to_owned()) };
        if classes.is_empty() {
            return Err("en-tags.json has no classes".to_owned());
        }
        let weights = list
            .into_iter()
            .filter_map(|(feature, v)| {
                let Json::Obj(map) = v else { return None };
                let row: Vec<(usize, f32)> = map
                    .into_iter()
                    .filter_map(|(k, w)| match (k.parse::<usize>(), w) {
                        (Ok(k), Json::Num(w)) => Some((k, w as f32)),
                        _ => None,
                    })
                    .collect();
                Some((feature, row))
            })
            .collect();
        Ok(Tags { classes, words, weights })
    }

    /// The word (lower case) is one whose tag the perceptron guesses.
    pub fn knows(&self, lower: &str) -> bool {
        self.words.contains(lower)
    }

    /// The tag of word number `at` of `words` (spaCy's `X` is `XX`).
    pub fn tag_of(&self, words: &[String], at: usize) -> String {
        let mut score = vec![0f32; self.classes.len()];
        for feature in features(words, at) {
            if let Some(row) = self.weights.get(&feature) {
                for (k, w) in row {
                    if let Some(s) = score.get_mut(*k) {
                        *s += w;
                    }
                }
            }
        }
        let mut best = 0;
        for k in 1..score.len() {
            if score[k] > score[best] {
                best = k;
            }
        }
        match self.classes[best].as_str() {
            "X" => "XX".to_owned(),
            other => other.to_owned(),
        }
    }
}

/// What the perceptron looks at: the word, its shape, and the words and word endings around it (html `tagFeatures`).
fn features(words: &[String], at: usize) -> Vec<String> {
    let get = |j: isize| -> String {
        match usize::try_from(j).ok().and_then(|k| words.get(k)) {
            Some(w) => w.to_lowercase(),
            None if j < 0 => "<s>".to_owned(),
            None => "</s>".to_owned(),
        }
    };
    let tail = |s: &str, n: usize| -> String {
        let c: Vec<char> = s.chars().collect();
        c[c.len().saturating_sub(n)..].iter().collect()
    };
    let at_i = at as isize;
    let (w, p1, p2, n1, n2) = (get(at_i), get(at_i - 1), get(at_i - 2), get(at_i + 1), get(at_i + 2));
    let word = &words[at];
    let first: String = word.chars().take(1).collect();
    let shape = if py_upper(word) && word.chars().count() > 1 {
        "A"
    } else if py_upper(&first) {
        "Aa"
    } else {
        "a"
    };
    vec![
        "b".to_owned(),
        format!("w={w}"),
        format!("s={shape}|{w}"),
        format!("p1={p1}"),
        format!("n1={n1}"),
        format!("p2={p2}"),
        format!("n2={n2}"),
        format!("wp={w}|{p1}"),
        format!("wn={w}|{n1}"),
        format!("wpp={w}|{p2}|{p1}"),
        format!("wnn={w}|{n1}|{n2}"),
        format!("p1s={}", tail(&p1, 2)),
        format!("n1s={}", tail(&n1, 2)),
        format!("n1t={}", tail(&n1, 3)),
        format!("p1t={}", tail(&p1, 3)),
        format!("wps={w}|{}", tail(&p1, 2)),
        format!("wns={w}|{}", tail(&n1, 2)),
    ]
}
