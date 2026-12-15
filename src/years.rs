//! Four digits: a year ("nineteen eighty-four") or an amount ("two thousand one hundred and twenty")? Not in the html, which says year
//! for every four digits. The sentence round the number decides, as text normalisation for speech does: the non-standard word
//! classes of Sproat et al. 2001 (a four digit number next to a month is a year), Festival's notes (1100 meters is eleven hundred or
//! one thousand one hundred), and US patent 10395654 (an address number is read in pairs, a count is not). Small word lists, no model.
//! An amount gets a comma (`2,120`), which `numbers::get_number` reads as a whole number.

/// A year follows these: `in 2005`, `since 1990`, `by 2120`. With one of them 1000 to 2999 is a year.
const BEFORE_YEAR: &[&str] = &["in", "since", "until", "till", "by", "during", "circa", "c", "year", "from", "before", "after", "between", "early", "late", "mid"];
/// An amount follows these: `about 1500`, `over 2005`.
const BEFORE_AMOUNT: &[&str] = &["about", "around", "approximately", "roughly", "nearly", "almost", "over", "under", "some", "only", "estimated", "than", "cost", "costs", "paid", "pay", "sold", "earned", "scored", "worth", "plus", "minus"];
const MONTHS: &[&str] = &[
    "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december", "jan", "feb", "mar",
    "apr", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec",
];
/// A year comes before these: `300 BC`.
const ERAS: &[&str] = &["ad", "bc", "bce", "ce"];
/// An amount comes before these: `2120 copies`, `1500 km`.
const UNITS: &[&str] = &[
    "people", "persons", "men", "women", "children", "kids", "copies", "books", "words", "pages", "items", "units", "users", "votes", "voters",
    "members", "students", "soldiers", "troops", "employees", "workers", "jobs", "houses", "homes", "cars", "dollars", "pounds", "euros", "cents",
    "pence", "years", "months", "weeks", "days", "hours", "minutes", "seconds", "miles", "mile", "km", "kilometres", "kilometers", "metres",
    "meters", "feet", "foot", "yards", "inches", "cm", "mm", "kg", "kilograms", "grams", "tons", "tonnes", "lbs", "litres", "liters", "ml",
    "calories", "kcal", "kb", "mb", "gb", "hz", "watts", "volts", "degrees", "percent", "per", "times", "points", "steps", "calls", "cases",
    "deaths", "ships", "planes", "tanks", "species", "stars", "acres", "hectares", "barrels", "bytes", "views", "likes", "each", "apiece", "more", "fewer", "less", "total",
];
/// Letters after four digits that make an amount: `1500m`, `2000kg`. Other letters (`2005b`, a code) leave the number alone.
const UNIT_SUFFIXES: &[&str] = &[
    "m", "km", "kg", "cm", "mm", "g", "l", "ml", "kb", "mb", "gb", "tb", "hz", "khz", "mhz", "ghz", "w", "kw", "v", "ft", "lb", "lbs", "oz", "mph", "kph", "kcal",
    "cal", "k", "bn", "mn", "x", "px",
];

/// Words between two four-digit numbers that compare them: `1500 against 1450`, `1500 vs. 1450`.
const VERSUS: &[&str] = &["against", "versus", "vs"];

/// Words that open a sentence with a time: `In 2005 prices rose`.
const INTRO: &[&str] = &["in", "since", "until", "by", "during", "from", "before", "after", "between"];
/// A comma does not follow the year when one of these comes next: `From 2005 onwards`, `In 2005 alone`.
const NO_COMMA: &[&str] = &["to", "and", "or", "onwards", "onward", "on", "through", "till", "until", "alone", "only", "as", "ad", "bc", "bce", "ce", "of", "which", "that", "when"];

/// The text with a comma after a time that opens a sentence (`In 2005-2010 prices rose` is `In 2005 to 2010, prices rose`), as a
/// reader pauses there. Only `in`, `since`, ... at a sentence start or after `:` `;`, then a year or two (`2005 to 2010`), then a word. Not in the html.
pub fn comma_after_intro(text: &str) -> String {
    let mut words: Vec<String> = text.split(' ').map(str::to_owned).collect();
    let year = |w: &str| w.len() == 4 && w.chars().all(|c| c.is_ascii_digit()) && (1000..=2999).contains(&w.parse::<u32>().unwrap_or(0));
    let mut start = true;
    for i in 0..words.len() {
        let was_start = start;
        start = words[i].trim_end_matches(['"', '\'', ')', '\u{201D}', '\u{2019}']).ends_with(['.', '!', '?', ':', ';', '\u{2026}']);
        let first = words[i].trim_start_matches(['"', '\'', '(', '\u{201C}', '\u{2018}']).to_lowercase();
        if !(was_start && INTRO.contains(&first.as_str()) && words.get(i + 1).is_some_and(|w| year(w))) {
            continue;
        }
        let mut k = i + 1;
        if words.get(k + 1).is_some_and(|w| w == "to" || w == "and") && words.get(k + 2).is_some_and(|w| year(w)) {
            k += 2;
        }
        let comma = words.get(k + 1).is_some_and(|n| n.chars().next().is_some_and(char::is_alphabetic) && !NO_COMMA.contains(&n.to_lowercase().as_str()));
        if comma {
            words[k].push(',');
        }
    }
    words.join(" ")
}

/// The text with every four-digit number that is an amount written with a comma, so that it is not read as a year.
pub fn fix_years(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 4);
    let mut i = 0;
    while i < c.len() {
        if !c[i].is_ascii_digit() {
            out.push(c[i]);
            i += 1;
            continue;
        }
        // The whole run of digits is looked at once.
        let mut end = i;
        while end < c.len() && c[end].is_ascii_digit() {
            end += 1;
        }
        let alone = i == 0 || !joined_before(c[i - 1]);
        if alone && end - i == 4 && c[i] != '0' && amount(&c, i, end) {
            out.push(c[i]);
            out.push(',');
            out.extend(&c[i + 1..end]);
        } else {
            out.extend(&c[i..end]);
        }
        i = end;
    }
    out
}

/// The character before a number that makes it part of something else: a letter, a decimal point, a time, a date, a price, a code.
fn joined_before(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, ',' | '.' | ':' | '/' | '-' | '\u{2013}' | '$' | '\u{a3}' | '\u{20ac}' | '#' | '+' | '_')
}

/// The four digits `c[start..end]` are an amount, not a year.
fn amount(c: &[char], start: usize, end: usize) -> bool {
    let n: u32 = c[start..end].iter().collect::<String>().parse().unwrap_or(0);
    let after = c.get(end).copied();
    // `2005/06`, `10:30`, `1980's`: left to the old way.
    if matches!(after, Some(':' | '/' | '_' | '\'' | '\u{2019}')) {
        return false;
    }
    // `2005-10-12`, `1,250`, `1.5`.
    if matches!(after, Some('-' | '\u{2013}' | ',' | '.')) && c.get(end + 1).is_some_and(|x| x.is_ascii_digit()) {
        return false;
    }
    let letters = c[end..].iter().take_while(|x| x.is_ascii_lowercase()).count();
    if c.get(end + letters).is_some_and(|x| x.is_alphanumeric()) {
        return false;
    }
    if letters > 0 {
        // `1990s` and `1500th` stay; `1500m` is an amount; `2005b` stays.
        let suffix: String = c[end..end + letters].iter().collect();
        return UNIT_SUFFIXES.contains(&suffix.as_str());
    }
    // `March 12, 2120` is a year.
    if date_before(c, start) {
        return false;
    }
    let after_word = word_after(c, end);
    // `1500 to 2000 people`: both are amounts.
    if after_word.as_deref() == Some("to") && range_amount(c, end) {
        return true;
    }
    // `scored 1500 against 1450`, `1500 vs 1450 points`: the pair is read one way.
    if let Some(v) = pair_verdict(c, start, end) {
        return v;
    }
    !is_year(n, word_before(c, start).as_deref(), after_word.as_deref())
}

/// The two numbers of `1500 vs 1450` are read the same way, so one word on either side decides for both: a unit after the second
/// (`points`) = amounts; a year word before the first (`in`, a month) or an era after the second = years; an amount word up to three
/// words before the first (`scored`, `won`, `paid`, `about`) = amounts. Nothing says: `None`, each number is read as alone (a year).
/// `c[start..end]` is either number of the pair. Years beat the amount word (`in 2008 versus 2012`); a unit beats both.
fn pair_verdict(c: &[char], start: usize, end: usize) -> Option<bool> {
    let (a, b) = match pair_after(c, end) {
        Some(b) => ((start, end), b),
        None => (pair_before(c, start)?, (start, end)),
    };
    if pair_after(c, a.1) != Some(b) {
        return None;
    }
    let after_b = word_after(c, b.1);
    if after_b.as_deref().is_some_and(|w| UNITS.contains(&w)) {
        return Some(true);
    }
    let before = word_before(c, a.0);
    if after_b.as_deref().is_some_and(|w| ERAS.contains(&w)) || before.as_deref().is_some_and(|w| MONTHS.contains(&w) || BEFORE_YEAR.contains(&w)) {
        return Some(false);
    }
    if words_before(c, a.0, 3).iter().any(|w| w == "won" || BEFORE_AMOUNT.contains(&w.as_str())) {
        return Some(true);
    }
    None
}

/// `c[end..]` is a word of `VERSUS` (a full stop may follow), a space, then four digits on their own: the range of those digits.
fn pair_after(c: &[char], end: usize) -> Option<(usize, usize)> {
    let mut k = end;
    while k < c.len() && c[k].is_whitespace() {
        k += 1;
    }
    let from = k;
    while k < c.len() && c[k].is_ascii_alphabetic() {
        k += 1;
    }
    let word: String = c[from..k].iter().collect::<String>().to_lowercase();
    if !VERSUS.contains(&word.as_str()) {
        return None;
    }
    if c.get(k) == Some(&'.') {
        k += 1;
    }
    let gap = k;
    while k < c.len() && c[k].is_whitespace() {
        k += 1;
    }
    if k == gap {
        return None;
    }
    plain_four(c, k)
}

/// The four digits before a `VERSUS` word that ends just before `start`: the range of those digits.
fn pair_before(c: &[char], start: usize) -> Option<(usize, usize)> {
    let mut k = start;
    while k > 0 && c[k - 1].is_whitespace() {
        k -= 1;
    }
    if k == start {
        return None;
    }
    if k > 0 && c[k - 1] == '.' {
        k -= 1;
    }
    while k > 0 && c[k - 1].is_ascii_alphabetic() {
        k -= 1;
    }
    while k > 0 && c[k - 1].is_whitespace() {
        k -= 1;
    }
    if k < 4 {
        return None;
    }
    let a = k - 4;
    if a > 0 && joined_before(c[a - 1]) {
        return None;
    }
    plain_four(c, a).filter(|r| r.1 == k)
}

/// Four digits at `from` (not a leading 0) that nothing is joined to: `1450`, not `1450m`, `1450:30`, `1450.5`, `1450-12`.
fn plain_four(c: &[char], from: usize) -> Option<(usize, usize)> {
    let end = from + 4;
    if end > c.len() || c[from] == '0' || !c[from..end].iter().all(|x| x.is_ascii_digit()) {
        return None;
    }
    match c.get(end).copied() {
        Some(x) if x.is_alphanumeric() || matches!(x, ':' | '/' | '_' | '\'' | '\u{2019}' | '-' | '\u{2013}') => return None,
        Some('.' | ',') if c.get(end + 1).is_some_and(|y| y.is_ascii_digit()) => return None,
        _ => {}
    }
    Some((from, end))
}

/// Up to `n` words before `start`, nearest first, lower case. Stops at a mark or a number.
fn words_before(c: &[char], start: usize, n: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut k = start;
    while out.len() < n {
        while k > 0 && c[k - 1].is_whitespace() {
            k -= 1;
        }
        let end = k;
        while k > 0 && c[k - 1].is_alphabetic() {
            k -= 1;
        }
        if k == end {
            break;
        }
        out.push(c[k..end].iter().collect::<String>().to_lowercase());
    }
    out
}

/// `to`, then four digits that a unit follows, come after `c[end..]` (which starts at the word `to`).
fn range_amount(c: &[char], end: usize) -> bool {
    let mut k = end;
    while k < c.len() && c[k].is_whitespace() {
        k += 1;
    }
    k += 2;
    while k < c.len() && c[k].is_whitespace() {
        k += 1;
    }
    let from = k;
    while k < c.len() && c[k].is_ascii_digit() {
        k += 1;
    }
    k - from == 4 && word_after(c, k).is_some_and(|w| UNITS.contains(&w.as_str()))
}

/// A month and a day with a comma come before the number: `March 12, `, `12 March, `, `March, `.
fn date_before(c: &[char], start: usize) -> bool {
    let mut k = start;
    while k > 0 && c[k - 1].is_whitespace() {
        k -= 1;
    }
    if k == 0 || c[k - 1] != ',' {
        return false;
    }
    k -= 1;
    if word_before(c, k).is_some_and(|w| MONTHS.contains(&w.as_str())) {
        return true;
    }
    // The day may end in st, nd, rd, th.
    while k > 0 && c[k - 1].is_ascii_lowercase() {
        k -= 1;
    }
    let day_end = k;
    while k > 0 && c[k - 1].is_ascii_digit() {
        k -= 1;
    }
    day_end - k >= 1 && day_end - k <= 2 && word_before(c, k).is_some_and(|w| MONTHS.contains(&w.as_str()))
}

/// The word before the number or after it decides. Without a word that says, 1100 to 2099 is a year.
fn is_year(n: u32, before: Option<&str>, after: Option<&str>) -> bool {
    if after.is_some_and(|w| UNITS.contains(&w)) {
        return false;
    }
    if after.is_some_and(|w| ERAS.contains(&w)) || before.is_some_and(|w| MONTHS.contains(&w)) {
        return true;
    }
    if before.is_some_and(|w| BEFORE_AMOUNT.contains(&w)) {
        return false;
    }
    if before.is_some_and(|w| BEFORE_YEAR.contains(&w)) {
        return (1000..=2999).contains(&n);
    }
    (1100..=2099).contains(&n)
}

/// The letters before the number, with white space and one full stop between: `in`, `c.`. None after other marks (`(`, `,`).
fn word_before(c: &[char], start: usize) -> Option<String> {
    let mut k = start;
    while k > 0 && c[k - 1].is_whitespace() {
        k -= 1;
    }
    if k > 0 && c[k - 1] == '.' {
        k -= 1;
    }
    let end = k;
    while k > 0 && c[k - 1].is_alphabetic() {
        k -= 1;
    }
    (k < end).then(|| c[k..end].iter().collect::<String>().to_lowercase())
}

/// The letters after the number, after white space.
fn word_after(c: &[char], end: usize) -> Option<String> {
    let mut k = end;
    while k < c.len() && c[k].is_whitespace() {
        k += 1;
    }
    let from = k;
    while k < c.len() && c[k].is_alphabetic() {
        k += 1;
    }
    (k > from).then(|| c[from..k].iter().collect::<String>().to_lowercase())
}
