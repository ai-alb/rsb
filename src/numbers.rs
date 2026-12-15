//! Numbers and clock times as words, the way the html reads them (`getNumber`, `fixTimes`, `cardinal`, `ordinal`, `year`,
//! `decimal`; misaki-en with num2words): `1984` is "nineteen eighty-four", `3rd` "third", `$5.50` "five dollars and fifty cents".
//! The words are looked up like any other word (`g2p.rs`). British: `and` comes after `hundred` and before the last two digits
//! (`one hundred and twenty`, `two thousand and five`), the usual way for a British voice (user 2026-12-15).

const ONES: [&str; 20] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen",
    "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
];
const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
const SCALES: [&str; 12] = [
    "", "thousand", "million", "billion", "trillion", "quadrillion", "quintillion", "sextillion", "septillion", "octillion",
    "nonillion", "decillion",
];
/// Ends of a number that make it an ordinal (html `ORDINALS`).
pub const ORDINALS: [&str; 4] = ["st", "nd", "rd", "th"];

/// The word of the note and of the coin (html `CURRENCIES`).
pub fn currency_units(symbol: char) -> Option<(&'static str, &'static str)> {
    match symbol {
        '$' => Some(("dollar", "cent")),
        '£' => Some(("pound", "pence")),
        '€' => Some(("euro", "cent")),
        _ => None,
    }
}

/// A number token read as words, with the letters that ended it (`s`, `'s`, `ed`, `'d`, `ing`, `th`, ...).
pub struct Number {
    pub words: Vec<String>,
    pub suffix: String,
}

fn under1000(mut n: usize, out: &mut Vec<String>) {
    if n >= 100 {
        out.push(ONES[n / 100].to_owned());
        out.push("hundred".to_owned());
        n %= 100;
        // British: one hundred and five.
        if n > 0 {
            out.push("and".to_owned());
        }
    }
    if n >= 20 {
        out.push(TENS[n / 10].to_owned());
        if n % 10 > 0 {
            out.push(ONES[n % 10].to_owned());
        }
    } else if n > 0 || out.is_empty() {
        out.push(ONES[n].to_owned());
    }
}

/// The words of a whole number given as digits. Beyond the 36 digits that have a name, each digit is read alone.
pub fn cardinal(digits: &str) -> Vec<String> {
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return vec!["zero".to_owned()];
    }
    if digits.len() > SCALES.len() * 3 {
        return digits.chars().filter_map(|c| c.to_digit(10)).map(|d| ONES[d as usize].to_owned()).collect();
    }
    let mut out = Vec::new();
    let groups = digits.len().div_ceil(3);
    // The first group has one to three digits, the others three.
    let mut at = 0;
    let mut len = digits.len() - (groups - 1) * 3;
    for k in (0..groups).rev() {
        let group: usize = digits[at..at + len].parse().unwrap_or(0);
        at += len;
        len = 3;
        if group > 0 {
            // British: two thousand and five (not before a hundreds group: two thousand one hundred).
            if k == 0 && group < 100 && !out.is_empty() {
                out.push("and".to_owned());
            }
            under1000(group, &mut out);
            if k > 0 {
                out.push(SCALES[k].to_owned());
            }
        }
    }
    out
}

/// The last word of a number made an ordinal: one - first, twenty - twentieth, hundred - hundredth.
pub fn ordinal(mut words: Vec<String>) -> Vec<String> {
    if let Some(last) = words.last_mut() {
        *last = match last.as_str() {
            "one" => "first".to_owned(),
            "two" => "second".to_owned(),
            "three" => "third".to_owned(),
            "five" => "fifth".to_owned(),
            "eight" => "eighth".to_owned(),
            "nine" => "ninth".to_owned(),
            "twelve" => "twelfth".to_owned(),
            w if w.ends_with('y') => format!("{}ieth", &w[..w.len() - 1]),
            w => format!("{w}th"),
        };
    }
    words
}

/// Four digits as a year: 1984 - nineteen eighty-four, 1905 - nineteen oh five, 1900 - nineteen hundred, 2005 - two thousand and five, 2010 - two thousand and ten (British, to 2019).
pub fn year(digits: &str) -> Vec<String> {
    let n: usize = digits.parse().unwrap_or(0);
    let (high, low) = (n / 100, n % 100);
    if high == 0 || (high % 10 == 0 && low < 10) || (2001..=2019).contains(&n) {
        return cardinal(digits);
    }
    let mut out = cardinal(&high.to_string());
    match low {
        0 => out.push("hundred".to_owned()),
        1..=9 => {
            out.push("oh".to_owned());
            out.extend(cardinal(&low.to_string()));
        }
        _ => out.extend(cardinal(&low.to_string())),
    }
    out
}

/// `3.14` as three point one four. Zeros at the end of the fraction are not said (html `parseFloat`): `3.10` is three point one.
fn decimal(text: &str) -> Vec<String> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let fraction = fraction.trim_end_matches('0');
    let mut out = cardinal(whole);
    if !fraction.is_empty() {
        out.push("point".to_owned());
        out.extend(fraction.chars().filter_map(|c| c.to_digit(10)).map(|d| ONES[d as usize].to_owned()));
    }
    out
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

/// Each digit read alone.
fn alone(digits: &str, out: &mut Vec<String>) {
    for d in digits.chars() {
        out.extend(cardinal(&d.to_string()));
    }
}

/// A money amount has no fraction or one of at most two digits (html `Lexicon.isCurrency`).
fn is_currency(word: &str) -> bool {
    match word.split_once('.') {
        None => true,
        Some((_, fraction)) => !fraction.contains('.') && fraction.chars().count() < 3,
    }
}

/// A number token as words (html `getNumber`). `word`: digits with `,` and `.` inside, a `-` before them only when `head`, and
/// the ending letters after. `head`: the token starts its word, not `12` in `10-12`. `currency`: the symbol before the amount.
pub fn get_number(word: &str, currency: Option<char>, head: bool) -> Option<Number> {
    let cut = word.trim_end_matches(|c: char| c.is_ascii_lowercase() || c == '\'').len();
    let (mut word, suffix) = (&word[..cut], &word[cut..]);
    let mut out: Vec<String> = Vec::new();
    if let Some(rest) = word.strip_prefix('-') {
        out.push("minus".to_owned());
        word = rest;
    }
    let units = currency.and_then(currency_units);
    let ordinal_end = ORDINALS.contains(&suffix);
    if is_digits(word) && ordinal_end {
        out.extend(ordinal(cardinal(word)));
    } else if out.is_empty() && word.chars().count() == 4 && units.is_none() && is_digits(word) {
        out.extend(year(word));
    } else if !head && !word.contains('.') {
        let num = word.replace(',', "");
        if num.starts_with('0') || num.len() > 3 {
            alone(&num, &mut out);
        } else if num.len() == 3 && !num.ends_with("00") {
            // 305 is three oh five, 342 is three forty-two.
            out.extend(cardinal(&num[..1]));
            if num[1..].starts_with('0') {
                out.push("O".to_owned());
                out.extend(cardinal(&num[2..]));
            } else {
                out.extend(cardinal(&num[1..]));
            }
        } else {
            out.extend(cardinal(&num));
        }
    } else if word.split('.').count() > 2 || !head {
        // 3.2.1 or 192.168.0.1: each part on its own.
        for num in word.replace(',', "").split('.') {
            if num.is_empty() {
                continue;
            }
            if num.starts_with('0') || (num.len() != 2 && num[1..].chars().any(|c| c != '0')) {
                alone(num, &mut out);
            } else {
                out.extend(cardinal(num));
            }
        }
    } else if let (Some((note, coin)), true) = (units, is_currency(word)) {
        let clean = word.replace(',', "");
        let zero = |s: &str| s.chars().all(|c| c == '0');
        let mut parts: Vec<(&str, &str)> = clean.split('.').take(2).zip([note, coin]).collect();
        if parts.len() > 1 {
            if zero(parts[1].0) {
                parts.truncate(1);
            } else if zero(parts[0].0) {
                parts.remove(0);
            }
        }
        for (i, (num, unit)) in parts.iter().enumerate() {
            if i > 0 {
                out.push("and".to_owned());
            }
            out.extend(cardinal(num));
            let one = num.trim_start_matches('0') == "1";
            out.push(if one || *unit == "pence" { (*unit).to_owned() } else { format!("{unit}s") });
        }
    } else if is_digits(word) {
        out.extend(cardinal(word));
    } else if !word.contains('.') {
        let num = word.replace(',', "");
        out.extend(if ordinal_end { ordinal(cardinal(&num)) } else { cardinal(&num) });
    } else {
        let num = word.replace(',', "");
        match num.strip_prefix('.') {
            Some(fraction) => {
                out.push("point".to_owned());
                out.extend(fraction.chars().flat_map(|c| cardinal(&c.to_string())));
            }
            None => out.extend(decimal(&num)),
        }
    }
    if out.is_empty() {
        return None;
    }
    Some(Number { words: out, suffix: suffix.to_owned() })
}

/// The digits of `word` when only marks follow them (`000.`, `000)`), else None.
fn bare_digits(word: &str) -> Option<&str> {
    let d = word.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '\"', '\'', '\u{201D}', '\u{2019}']);
    (!d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).then_some(d)
}

/// Thousands written in groups with spaces (`1 000 000`, `12 345`, `$1 000`): how many words after `words[i]` belong to the number
/// that starts there, 0 when none. Groups are three digits; the first word has one to three digits and no leading 0. `341 980 164` is
/// a list, not a number: a first group of three digits counts only when the next group starts with 0 (`100 000`). Marks after a
/// group end the number. Not in the html (R30).
pub fn group_len(words: &[&str], i: usize) -> usize {
    let first = words[i].trim_start_matches(['$', '\u{a3}', '\u{20ac}']);
    if !(1..=3).contains(&first.len()) || first.starts_with('0') || !first.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }
    let mut n = 0;
    while let Some(w) = words.get(i + 1 + n) {
        match bare_digits(w) {
            Some(d) if d.len() == 3 => n += 1,
            _ => break,
        }
        if bare_digits(w).is_some_and(|d| d.len() != w.len()) {
            break;
        }
    }
    if n > 0 && (first.len() < 3 || words[i + 1].starts_with('0')) {
        n
    } else {
        0
    }
}

/// The text with each number written in groups with spaces joined by commas (`1 000 000` is `1,000,000`), so that it is said as one
/// number. The gap may be a no-break, thin or narrow no-break space between digits (the other uses of those spaces are left alone).
pub fn fix_groups(text: &str) -> String {
    // SI style (BIPM, NIST) writes the group gap as a space, often a thin one; books may use a no-break or narrow no-break space.
    let c: Vec<char> = text.chars().collect();
    let text: String = c
        .iter()
        .enumerate()
        .map(|(i, &ch)| {
            let gap = matches!(ch, '\u{a0}' | '\u{2009}' | '\u{202f}') && i > 0 && c[i - 1].is_ascii_digit() && c.get(i + 1).is_some_and(|n| n.is_ascii_digit());
            if gap { ' ' } else { ch }
        })
        .collect();
    let words: Vec<&str> = text.split(' ').collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < words.len() {
        if i > 0 {
            out.push(' ');
        }
        let n = group_len(&words, i);
        out.push_str(words[i]);
        for w in &words[i + 1..=i + n] {
            out.push(',');
            out.push_str(w);
        }
        i += n + 1;
    }
    out
}

/// Not in the html: `2005-2010` (or with an en dash) is said "2005 to 2010", the hyphen says nothing. Only two numbers of 1 to 4
/// digits with nothing joined to them: not `2005-10-12`, `555-1234-5`, `COVID-19`, `1,250-1,300`, `3:30-4:30`, `v1.2-3`.
pub fn fix_ranges(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 8);
    for (i, ch) in c.iter().enumerate() {
        if matches!(*ch, '-' | '\u{2013}') && range_at(&c, i) {
            out.push_str(" to ");
        } else {
            out.push(*ch);
        }
    }
    out
}

/// The dash at `at` sits between two numbers of 1 to 4 digits that nothing else is joined to.
fn range_at(c: &[char], at: usize) -> bool {
    let digit = |k: usize| c.get(k).is_some_and(|x| x.is_ascii_digit());
    let mut left = at;
    while left > 0 && digit(left - 1) {
        left -= 1;
    }
    if at - left == 0 || at - left > 4 {
        return false;
    }
    if left > 0 && (c[left - 1].is_alphanumeric() || matches!(c[left - 1], ':' | '.' | ',' | '/' | '-' | '\u{2013}' | '$' | '\u{a3}' | '\u{20ac}' | '#' | '+' | '_')) {
        return false;
    }
    let mut right = at + 1;
    while digit(right) {
        right += 1;
    }
    if right - (at + 1) == 0 || right - (at + 1) > 4 {
        return false;
    }
    match c.get(right).copied() {
        None => true,
        Some(x) if x.is_alphanumeric() || matches!(x, ':' | '/' | '-' | '\u{2013}' | '_') => false,
        Some('.' | ',') => !digit(right + 1),
        Some(_) => true,
    }
}

/// Clock times the html rewrites before it reads (`fixTimes`): misaki says "ten zero zero" for 10:00 and "two zero five" for 2:05,
/// and "3.30 pm" as a decimal. 10:00 - "10 o'clock", 0:00 - "midnight", 14:00 - "14 hundred hours", 2:05 - "2 oh 5",
/// 3.30 pm - "3:30 pm". Other times are left as they are (hour 0-24, minutes 00-59).
pub fn fix_times(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < c.len() {
        let after_number = i > 0 && matches!(c[i - 1], '0'..='9' | ':' | '.' | '/' | '-');
        if c[i].is_ascii_digit() && !after_number {
            if let Some((end, said)) = time_at(&c, i) {
                out.push_str(&said);
                i = end;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// The time that starts at `start` and the place it ends, if it is one that is rewritten.
fn time_at(c: &[char], start: usize) -> Option<(usize, String)> {
    let digit = |i: usize| c.get(i).is_some_and(|x| x.is_ascii_digit());
    let mut i = start + 1;
    if digit(i) {
        i += 1;
    }
    let hours: String = c[start..i].iter().collect();
    let sep = c.get(i).copied().filter(|&x| x == ':' || x == '.')?;
    if !(digit(i + 1) && digit(i + 2)) {
        return None;
    }
    let minutes: String = c[i + 1..i + 3].iter().collect();
    i += 3;
    if digit(i) || c.get(i) == Some(&':') {
        return None;
    }
    let (end, suffix): (usize, String) = match meridian(c, i) {
        Some(end) => (end, c[i..end].iter().collect()),
        None => (i, String::new()),
    };
    let (hn, mn): (u32, u32) = (hours.parse().ok()?, minutes.parse().ok()?);
    if hn > 24 || mn > 59 || (sep == '.' && suffix.is_empty()) {
        return None;
    }
    let said = if mn >= 10 {
        if sep == ':' {
            return None;
        }
        format!("{hours}:{minutes}{suffix}")
    } else if mn == 0 {
        if !suffix.is_empty() {
            format!("{hours}{suffix}")
        } else if hn == 0 || hn == 24 {
            "midnight".to_owned()
        } else if hn <= 12 {
            format!("{hours} o'clock")
        } else if hundred_hours(&c[end..]) {
            format!("{hours} hundred")
        } else {
            format!("{hours} hundred hours")
        }
    } else {
        format!("{hours} oh {mn}{suffix}")
    };
    Some((end, said))
}

/// `am`, `p.m.`, ` PM` and so on, not followed by a letter: where it ends.
fn meridian(c: &[char], from: usize) -> Option<usize> {
    let mut j = from;
    if c.get(j).is_some_and(|x| x.is_whitespace()) {
        j += 1;
    }
    if !c.get(j).is_some_and(|&x| matches!(x, 'a' | 'A' | 'p' | 'P')) {
        return None;
    }
    j += 1;
    if c.get(j) == Some(&'.') {
        j += 1;
    }
    if c.get(j).is_some_and(|x| x.is_whitespace()) {
        j += 1;
    }
    if !c.get(j).is_some_and(|&x| matches!(x, 'm' | 'M')) {
        return None;
    }
    j += 1;
    if c.get(j).is_some_and(|x| x.is_ascii_alphabetic()) {
        return None;
    }
    Some(j)
}

/// The text goes on with "hr", "hrs", "hour" or "hours" after white space: 14:00 hours is not "hundred hours hours".
fn hundred_hours(rest: &[char]) -> bool {
    let spaces = rest.iter().take_while(|x| x.is_whitespace()).count();
    if spaces == 0 {
        return false;
    }
    let word: String = rest[spaces..].iter().copied().take_while(|x| x.is_alphanumeric() || *x == '_').collect();
    matches!(word.to_lowercase().as_str(), "hr" | "hrs" | "hour" | "hours")
}
