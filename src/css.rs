//! The part of book CSS that is honoured. Theme still wins: colour, background, font family, body size,
//! line height and paragraph margins are never taken from the book.

use std::collections::HashMap;

use simplecss::{AttributeOperator, DeclarationTokenizer, Element, PseudoClass, Selector, SelectorToken, SelectorTokenizer, StyleSheet};

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Align {
    #[default]
    Unset,
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Raise {
    #[default]
    None,
    Sup,
    Sub,
}

/// Inherited text style. `scale`: size relative to the body text. `indent`: first line, in body em.
#[derive(Clone, Copy, PartialEq)]
pub struct Style {
    pub scale: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub raise: Raise,
    pub align: Align,
    pub indent: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self { scale: 1.0, bold: false, italic: false, underline: false, raise: Raise::None, align: Align::Unset, indent: 0.0 }
    }
}

/// Style of one element. `top` and `bottom` margins (body em) are not inherited.
#[derive(Clone, Copy, Default)]
pub struct Computed {
    pub style: Style,
    pub top: f32,
    pub bottom: f32,
    pub hidden: bool,
}

#[derive(Clone, Copy)]
struct El<'a, 'i>(roxmltree::Node<'a, 'i>);

impl Element for El<'_, '_> {
    fn parent_element(&self) -> Option<Self> {
        self.0.parent_element().map(El)
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        self.0.prev_sibling_element().map(El)
    }

    fn has_local_name(&self, name: &str) -> bool {
        self.0.tag_name().name() == name
    }

    fn attribute_matches(&self, local_name: &str, operator: AttributeOperator<'_>) -> bool {
        self.0.attribute(local_name).is_some_and(|v| operator.matches(v))
    }

    fn pseudo_class_matches(&self, class: PseudoClass<'_>) -> bool {
        match class {
            PseudoClass::FirstChild => self.prev_sibling_element().is_none(),
            PseudoClass::Link => self.0.attribute("href").is_some(),
            _ => false,
        }
    }
}

/// What the last part of a selector needs from the element, so that most rules are never tried on most elements (R40).
enum Key {
    Id(String),
    Class(String),
    Tag(String),
    /// Anything else, or a selector that could not be read back: always tried.
    Open,
}

/// The key of a rule: one thing every matching element must have. Read back from the printed selector; a doubt gives `Open`.
fn key(selector: &Selector) -> Key {
    let text = selector.to_string();
    let (mut tag, mut class, mut id) = (None, None, None);
    let plain = |v: &str| !v.is_empty() && !v.contains(|c: char| c.is_whitespace() || c == '\'' || c == '"');
    for token in SelectorTokenizer::from(text.as_str()) {
        match token {
            // Only the last part counts: what stands before a combinator is another element.
            Ok(SelectorToken::DescendantCombinator | SelectorToken::ChildCombinator | SelectorToken::AdjacentCombinator) => (tag, class, id) = (None, None, None),
            Ok(SelectorToken::TypeSelector(name)) if plain(name) => tag = Some(name.to_owned()),
            Ok(SelectorToken::AttributeSelector("class", AttributeOperator::Contains(v))) if plain(v) && class.is_none() => class = Some(v.to_owned()),
            Ok(SelectorToken::AttributeSelector("id", AttributeOperator::Matches(v))) if plain(v) && id.is_none() => id = Some(v.to_owned()),
            Ok(_) => {}
            Err(_) => return Key::Open,
        }
    }
    match (id, class, tag) {
        (Some(v), _, _) => Key::Id(v),
        (None, Some(v), _) => Key::Class(v),
        (None, None, Some(v)) => Key::Tag(v),
        _ => Key::Open,
    }
}

/// A style sheet with its rules filed by the tag, class or id they need (R40): an element is matched against the rules that
/// can apply to it, not against every rule of the sheet.
pub struct Sheet<'a> {
    sheet: StyleSheet<'a>,
    by_tag: HashMap<String, Vec<usize>>,
    by_class: HashMap<String, Vec<usize>>,
    by_id: HashMap<String, Vec<usize>>,
    open: Vec<usize>,
}

impl<'a> Sheet<'a> {
    pub fn parse(text: &'a str) -> Self {
        let sheet = StyleSheet::parse(text);
        let (mut by_tag, mut by_class, mut by_id, mut open) = (HashMap::new(), HashMap::new(), HashMap::new(), Vec::new());
        for (i, rule) in sheet.rules.iter().enumerate() {
            match key(&rule.selector) {
                Key::Id(v) => by_id.entry(v).or_insert_with(Vec::new).push(i),
                Key::Class(v) => by_class.entry(v).or_insert_with(Vec::new).push(i),
                Key::Tag(v) => by_tag.entry(v).or_insert_with(Vec::new).push(i),
                Key::Open => open.push(i),
            }
        }
        Self { sheet, by_tag, by_class, by_id, open }
    }

    /// The rules that match `node`, in the order of the sheet.
    fn matching<'s>(&'s self, node: roxmltree::Node, element: &El, found: &mut Vec<&'s simplecss::Rule<'a>>) {
        let mut at: Vec<usize> = self.open.clone();
        at.extend(self.by_tag.get(node.tag_name().name()).into_iter().flatten());
        if !self.by_class.is_empty() {
            for class in node.attribute("class").unwrap_or("").split(' ') {
                at.extend(self.by_class.get(class).into_iter().flatten());
            }
        }
        if let Some(id) = node.attribute("id") {
            at.extend(self.by_id.get(id).into_iter().flatten());
        }
        at.sort_unstable();
        at.dedup();
        found.extend(at.into_iter().map(|i| &self.sheet.rules[i]).filter(|r| r.selector.matches(element)));
    }
}

/// A length in em of the element: `em`, `px` (16 px = 1 em) or plain 0.
fn length(v: &str) -> Option<f32> {
    let n = if let Some(n) = v.strip_suffix("rem").or_else(|| v.strip_suffix("em")) {
        n.parse::<f32>().ok()?
    } else if let Some(n) = v.strip_suffix("px") {
        n.parse::<f32>().ok()? / 16.0
    } else {
        v.parse::<f32>().ok().filter(|n| *n == 0.0)?
    };
    n.is_finite().then_some(n)
}

/// Declared values before they are turned into body em (margins and indent need the final size).
#[derive(Default)]
struct Raw {
    top: Option<f32>,
    bottom: Option<f32>,
    indent: Option<f32>,
}

fn apply(name: &str, value: &str, parent: &Style, c: &mut Computed, raw: &mut Raw) {
    let v = value.trim().to_ascii_lowercase();
    let v = v.as_str();
    let s = &mut c.style;
    match name {
        "text-align" => match v {
            "left" | "start" => s.align = Align::Left,
            "center" => s.align = Align::Center,
            "right" | "end" => s.align = Align::Right,
            "justify" => s.align = Align::Justify,
            _ => {}
        },
        "font-weight" => match v {
            "bold" | "bolder" | "600" | "700" | "800" | "900" => s.bold = true,
            "normal" | "lighter" | "100" | "200" | "300" | "400" | "500" => s.bold = false,
            _ => {}
        },
        "font-style" => match v {
            "italic" | "oblique" => s.italic = true,
            "normal" => s.italic = false,
            _ => {}
        },
        "font-size" => {
            // Absolute sizes (px, pt) are dropped: the reader sets the size.
            let factor = if let Some(n) = v.strip_suffix("rem") {
                n.parse::<f32>().ok().map(|n| n / parent.scale)
            } else if let Some(n) = v.strip_suffix("em") {
                n.parse::<f32>().ok()
            } else if let Some(n) = v.strip_suffix('%') {
                n.parse::<f32>().ok().map(|n| n / 100.0)
            } else {
                match v {
                    "smaller" | "small" => Some(0.83),
                    "larger" | "large" => Some(1.2),
                    "x-large" => Some(1.5),
                    "xx-large" => Some(2.0),
                    "x-small" => Some(0.7),
                    _ => None,
                }
            };
            if let Some(f) = factor.filter(|f| f.is_finite() && *f > 0.0) {
                s.scale = (parent.scale * f).clamp(0.5, 3.0);
            }
        }
        "text-decoration" | "text-decoration-line" => {
            if v.contains("underline") {
                s.underline = true;
            } else if v.contains("none") {
                s.underline = false;
            }
        }
        "vertical-align" => match v {
            "super" => s.raise = Raise::Sup,
            "sub" => s.raise = Raise::Sub,
            "baseline" => s.raise = Raise::None,
            _ => {}
        },
        "text-indent" => raw.indent = length(v).or(raw.indent),
        "margin-top" => raw.top = length(v).or(raw.top),
        "margin-bottom" => raw.bottom = length(v).or(raw.bottom),
        "margin" => {
            let parts: Vec<&str> = v.split_whitespace().collect();
            if let Some(first) = parts.first() {
                raw.top = length(first).or(raw.top);
                raw.bottom = length(parts.get(2).unwrap_or(first)).or(raw.bottom);
            }
        }
        "display" => c.hidden = v == "none",
        _ => {}
    }
}

/// UA defaults, then matching rules by specificity, then the `style` attribute, then `!important`.
pub fn compute(node: roxmltree::Node, parent: &Style, sheets: &[&Sheet]) -> Computed {
    let tag = node.tag_name().name();
    let mut c = Computed { style: *parent, ..Default::default() };
    let mut raw = Raw::default();
    let s = &mut c.style;
    let heading = match tag {
        "h1" => Some((2.0, 0.67)),
        "h2" => Some((1.5, 0.83)),
        "h3" => Some((1.17, 1.0)),
        "h4" => Some((1.0, 1.33)),
        "h5" => Some((0.83, 1.67)),
        "h6" => Some((0.67, 2.33)),
        _ => None,
    };
    if let Some((scale, margin)) = heading {
        s.scale = parent.scale * scale;
        s.bold = true;
        raw.top = Some(margin);
        raw.bottom = Some(margin);
    }
    match tag {
        "b" | "strong" | "th" => s.bold = true,
        "i" | "em" | "cite" | "dfn" | "var" | "address" => s.italic = true,
        "u" | "ins" => s.underline = true,
        "a" if node.attribute("href").is_some() => s.underline = true,
        "center" => s.align = Align::Center,
        "sup" => s.raise = Raise::Sup,
        "sub" => s.raise = Raise::Sub,
        "blockquote" => {
            raw.top = Some(1.0);
            raw.bottom = Some(1.0);
        }
        _ => {}
    }

    let element = El(node);
    let mut rules = Vec::new();
    for sheet in sheets {
        sheet.matching(node, &element, &mut rules);
    }
    rules.sort_by_key(|r| r.selector.specificity());
    let inline: Vec<_> = DeclarationTokenizer::from(node.attribute("style").unwrap_or("")).collect();
    for important in [false, true] {
        for d in rules.iter().flat_map(|r| r.declarations.iter()).chain(inline.iter()).filter(|d| d.important == important) {
            apply(d.name, d.value, parent, &mut c, &mut raw);
        }
    }

    // Raised text is small unless the book already gave it a size.
    if c.style.raise != parent.raise && c.style.raise != Raise::None && c.style.scale == parent.scale {
        c.style.scale = parent.scale * 0.75;
    }
    if let Some(indent) = raw.indent {
        c.style.indent = (indent * c.style.scale).clamp(0.0, 8.0);
    }
    // Paragraph margins belong to the reader's paragraph spacing.
    if tag != "p" {
        c.top = (raw.top.unwrap_or(0.0) * c.style.scale).clamp(0.0, 8.0);
        c.bottom = (raw.bottom.unwrap_or(0.0) * c.style.scale).clamp(0.0, 8.0);
    }
    c
}
