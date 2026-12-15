//! A second try for a file that is not well-formed XML because of its `&` signs (R52). The html reads such a file again as
//! `text/html`; here the named HTML entities become numeric ones and a bare `&` is escaped. Other faults stay faults.

/// `&nbsp;` to `&yuml;`: the name of code point 160 + the place in the list.
const LATIN1: [&str; 96] = [
    "nbsp", "iexcl", "cent", "pound", "curren", "yen", "brvbar", "sect", "uml", "copy", "ordf", "laquo", "not", "shy", "reg", "macr",
    "deg", "plusmn", "sup2", "sup3", "acute", "micro", "para", "middot", "cedil", "sup1", "ordm", "raquo", "frac14", "frac12", "frac34",
    "iquest", "Agrave", "Aacute", "Acirc", "Atilde", "Auml", "Aring", "AElig", "Ccedil", "Egrave", "Eacute", "Ecirc", "Euml", "Igrave",
    "Iacute", "Icirc", "Iuml", "ETH", "Ntilde", "Ograve", "Oacute", "Ocirc", "Otilde", "Ouml", "times", "Oslash", "Ugrave", "Uacute",
    "Ucirc", "Uuml", "Yacute", "THORN", "szlig", "agrave", "aacute", "acirc", "atilde", "auml", "aring", "aelig", "ccedil", "egrave",
    "eacute", "ecirc", "euml", "igrave", "iacute", "icirc", "iuml", "eth", "ntilde", "ograve", "oacute", "ocirc", "otilde", "ouml",
    "divide", "oslash", "ugrave", "uacute", "ucirc", "uuml", "yacute", "thorn", "yuml",
];

/// The other entities books use: punctuation, quotes, dashes, a few letters and signs.
const OTHER: [(&str, u32); 37] = [
    ("OElig", 338), ("oelig", 339), ("Scaron", 352), ("scaron", 353), ("Yuml", 376), ("fnof", 402), ("circ", 710), ("tilde", 732),
    ("ensp", 8194), ("emsp", 8195), ("thinsp", 8201), ("zwnj", 8204), ("zwj", 8205), ("lrm", 8206), ("rlm", 8207), ("ndash", 8211),
    ("mdash", 8212), ("lsquo", 8216), ("rsquo", 8217), ("sbquo", 8218), ("ldquo", 8220), ("rdquo", 8221), ("bdquo", 8222),
    ("dagger", 8224), ("Dagger", 8225), ("bull", 8226), ("hellip", 8230), ("permil", 8240), ("prime", 8242), ("Prime", 8243),
    ("lsaquo", 8249), ("rsaquo", 8250), ("euro", 8364), ("trade", 8482), ("minus", 8722), ("ne", 8800), ("infin", 8734),
];

fn code(name: &str) -> Option<u32> {
    if let Some(k) = LATIN1.iter().position(|n| *n == name) {
        return Some(160 + k as u32);
    }
    OTHER.iter().find(|(n, _)| *n == name).map(|&(_, c)| c)
}

/// What stands for the reference `&body;`: itself when XML knows it, the numeric form of a named HTML entity, else None.
fn known(body: &str) -> Option<String> {
    if let Some(num) = body.strip_prefix('#') {
        let ok = match num.strip_prefix(['x', 'X']) {
            Some(hex) => !hex.is_empty() && hex.bytes().all(|c| c.is_ascii_hexdigit()),
            None => !num.is_empty() && num.bytes().all(|c| c.is_ascii_digit()),
        };
        return ok.then(|| format!("&{body};"));
    }
    if matches!(body, "amp" | "lt" | "gt" | "quot" | "apos") {
        return Some(format!("&{body};"));
    }
    code(body).map(|c| format!("&#{c};"))
}

/// The text with every `&` that XML would refuse made safe.
pub fn repair(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len() + 16);
    let mut rest = xml;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let made = tail
            .find(';')
            .filter(|&e| e > 1 && e <= 12)
            .filter(|&e| tail[1..e].bytes().all(|c| c.is_ascii_alphanumeric() || c == b'#'))
            .and_then(|e| known(&tail[1..e]).map(|s| (e, s)));
        match made {
            Some((end, text)) => {
                out.push_str(&text);
                rest = &tail[end + 1..];
            }
            None => {
                out.push_str("&amp;");
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
