//! Stress marks of the phonemes: the port of html `applyStress`, `stressWeight` and the sound classes of misaki-en (html 777-815).

pub const PRIMARY: char = 'ˈ';
pub const SECONDARY: char = 'ˌ';

/// Sounds that count as a vowel (html `VOWELS`).
pub fn is_vowel(c: char) -> bool {
    "AIOQWYaiuæɑɒɔəɛɜɪʊʌᵻ".contains(c)
}

/// Sounds that count as a consonant (html `CONSONANTS`).
pub fn is_consonant(c: char) -> bool {
    "bdfhjklmnpstvwzðŋɡɹɾʃʒʤʧθ".contains(c)
}

/// Weight of a sound for the stress rule of words with a hyphen: a diphthong counts two (html `stressWeight`).
pub fn weight(ps: &str) -> usize {
    ps.chars().map(|c| if "AIOQWYʤʧ".contains(c) { 2 } else { 1 }).sum()
}

/// Moves the stress mark, put in front of the sounds, to just before the first vowel (html `restress`). `ps` has a vowel.
fn restress(mark: char, ps: &str) -> String {
    let mut a: Vec<char> = std::iter::once(mark).chain(ps.chars()).collect();
    let at = a.iter().enumerate().skip(1).find(|(_, c)| is_vowel(**c)).map_or(1, |(k, _)| k);
    a.remove(0);
    a.insert(at - 1, mark);
    a.into_iter().collect()
}

/// The sounds with the stress the rule asks for (html `applyStress`): -2 or less none, -1 secondary, 0 / 0.5 / 1 add a secondary
/// mark where there is none, 1 or more primary, more than 1 add a primary mark where there is none. `None` leaves them.
pub fn apply_stress(ps: Option<String>, stress: Option<f32>) -> Option<String> {
    let Some(stress) = stress else { return ps };
    let p = ps?;
    let none = !p.contains(PRIMARY) && !p.contains(SECONDARY);
    let no_vowel = !p.chars().any(is_vowel);
    if stress < -1.0 {
        return Some(p.replace([PRIMARY, SECONDARY], ""));
    }
    if stress == -1.0 || ((stress == 0.0 || stress == -0.5) && p.contains(PRIMARY)) {
        return Some(p.replace(SECONDARY, "").replace(PRIMARY, &SECONDARY.to_string()));
    }
    if (stress == 0.0 || stress == 0.5 || stress == 1.0) && none {
        return Some(if no_vowel { p } else { restress(SECONDARY, &p) });
    }
    if stress >= 1.0 && !p.contains(PRIMARY) && p.contains(SECONDARY) {
        return Some(p.replace(SECONDARY, &PRIMARY.to_string()));
    }
    if stress > 1.0 && none {
        return Some(if no_vowel { p } else { restress(PRIMARY, &p) });
    }
    Some(p)
}
