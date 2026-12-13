//! One XHTML body -> blocks of styled text.

use std::collections::HashMap;

use simplecss::StyleSheet;

use crate::css::{self, Style};
use crate::epub::{resolve, Block, Link, Span};

/// Text of the block being read, with its styled stretches.
#[derive(Default)]
struct Run {
    text: String,
    spans: Vec<Span>,
    /// Link and style the next characters get.
    link: Option<usize>,
    /// The link is the way back from a note.
    back: bool,
    style: Style,
    /// Style of the innermost block element.
    block: Style,
    /// Largest margin (body em) waiting for the next block.
    space: f32,
    /// Where the stretch since the last state change started.
    seg: usize,
}

impl Run {
    /// Ends the stretch before a state change; call before changing `link` or `style`.
    fn mark(&mut self) {
        let end = self.text.len();
        if end > self.seg {
            self.spans.push(Span { start: self.seg, end, link: self.link, style: self.style, back: self.back });
        }
        self.seg = end;
    }

    fn set(&mut self, style: Style) {
        if style != self.style {
            self.mark();
            self.style = style;
        }
    }

    /// A block with what is common to text and pictures.
    fn block(&mut self, text: String, spans: Vec<Span>, heading: bool, picture: Option<usize>) -> Block {
        let space = std::mem::take(&mut self.space);
        Block { text, spans, heading, chapter_start: false, picture, align: self.block.align, indent: self.block.indent, scale: self.block.scale, space }
    }
}

fn flush(run: &mut Run, heading: bool, out: &mut Vec<Block>) {
    run.mark();
    let ws = |c: char| c.is_ascii_whitespace();
    let t = run.text.trim_matches(ws);
    if !t.is_empty() {
        let lead = run.text.len() - run.text.trim_start_matches(ws).len();
        let max = t.len();
        let spans: Vec<Span> = run
            .spans
            .drain(..)
            .filter_map(|s| {
                let start = s.start.saturating_sub(lead);
                let end = s.end.saturating_sub(lead).min(max);
                (end > start).then_some(Span { start, end, ..s })
            })
            .collect();
        let text = t.to_owned();
        out.push(run.block(text, spans, heading, None));
    }
    run.text.clear();
    run.spans.clear();
    run.seg = 0;
}

/// What `blocks` needs to know about the file it reads.
pub struct Ctx<'a, 's> {
    /// Zip path of the file and its folder.
    pub file: &'a str,
    pub dir: &'a str,
    /// (file, id) -> blocks of the element at that id: its first block, and one past the last block of the
    /// nearest block element around it (a note of several paragraphs).
    pub anchors: &'a mut HashMap<(String, String), (usize, usize)>,
    pub links: &'a mut Vec<Link>,
    /// Style sheets of this file.
    pub sheets: &'a [&'a StyleSheet<'s>],
}

/// A link a reader can follow: http(s) / mailto, or a place in this book. Other schemes are ignored.
fn classify(href: &str, ctx: &Ctx) -> Option<Link> {
    let href = href.trim();
    if href.is_empty() {
        return None;
    }
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") {
        return Some(Link::Url(href.to_owned()));
    }
    let before_path = href.split(['/', '#', '?']).next().unwrap_or("");
    if before_path.contains(':') {
        return None;
    }
    let (path, frag) = href.split_once('#').unwrap_or((href, ""));
    let file = if path.is_empty() { ctx.file.to_owned() } else { resolve(ctx.dir, path) };
    Some(Link::Anchor { file, frag: frag.to_owned() })
}

/// The book marks this link as the way back from a note (html `fnTy`: `epub:type` or `role` holds "backlink").
fn is_backlink(node: roxmltree::Node) -> bool {
    node.attributes().any(|a| matches!(a.name(), "type" | "role") && a.value().contains("backlink"))
}

/// Document-order walk without recursion (a deeply nested file must not overflow the stack).
pub fn blocks(body: roxmltree::Node, out: &mut Vec<Block>, load: &mut dyn FnMut(&str) -> Option<usize>, ctx: &mut Ctx) {
    use roxmltree::NodeType;
    let mut run = Run::default();
    let mut heading = false;
    // Style and bottom margin of every open element; the base is what `html` and `body` pass down.
    let mut root = Style::default();
    for node in body.parent_element().into_iter().chain([body]) {
        root = css::compute(node, &root, ctx.sheets).style;
        root.scale = 1.0;
    }
    run.style = root;
    run.block = root;
    let mut open = vec![(root, 0.0_f32)];
    // Ids waiting for the end of their block element, one list per open block element that can hold a note.
    let mut holders: Vec<Vec<(String, String)>> = Vec::new();
    let mut stack = vec![(body, false)];
    while let Some((node, closing)) = stack.pop() {
        match node.node_type() {
            NodeType::Text => {
                for c in node.text().unwrap_or("").chars() {
                    if !c.is_ascii_whitespace() {
                        run.text.push(c);
                    } else if !run.text.is_empty() && !run.text.ends_with(' ') && !run.text.ends_with('\n') {
                        run.text.push(' ');
                    }
                }
            }
            NodeType::Element => {
                let name = node.tag_name().name();
                if matches!(name, "script" | "style") {
                    continue;
                }
                let is_heading = matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
                let is_block = is_heading
                    || matches!(name, "p" | "div" | "li" | "tr" | "blockquote" | "section" | "pre" | "hr" | "table" | "ul" | "ol" | "figure" | "figcaption" | "dt" | "dd" | "center" | "aside");
                let holds = is_heading || matches!(name, "p" | "li" | "dd" | "aside" | "blockquote" | "div" | "section");
                if closing {
                    if is_block {
                        flush(&mut run, heading, out);
                        heading = false;
                    }
                    if holds {
                        for key in holders.pop().unwrap_or_default() {
                            if let Some(anchor) = ctx.anchors.get_mut(&key) {
                                anchor.1 = out.len();
                            }
                        }
                    }
                    if name == "a" {
                        run.mark();
                        run.link = None;
                        run.back = false;
                    }
                    if name != "body" {
                        let bottom = open.pop().map_or(0.0, |(_, b)| b);
                        let parent = open.last().map_or(root, |&(s, _)| s);
                        run.set(parent);
                        if is_block {
                            run.block = parent;
                            run.space = run.space.max(bottom);
                        }
                    }
                    continue;
                }
                if name != "body" {
                    let parent = open.last().map_or(root, |&(s, _)| s);
                    let c = css::compute(node, &parent, ctx.sheets);
                    // Hidden content is skipped, unless something in it is a link target (popup footnotes).
                    if c.hidden && !node.descendants().any(|n| n.attribute("id").is_some()) {
                        continue;
                    }
                    open.push((c.style, c.bottom));
                    if is_block {
                        flush(&mut run, heading, out);
                        heading = is_heading;
                        run.space = run.space.max(c.top);
                        run.set(c.style);
                        run.block = c.style;
                    } else {
                        run.set(c.style);
                    }
                }
                // <img src>, and <image href> inside SVG (common for covers).
                if matches!(name, "img" | "image") {
                    let src = node
                        .attribute("src")
                        .or_else(|| node.attribute(("http://www.w3.org/1999/xlink", "href")))
                        .or_else(|| node.attribute("href"));
                    flush(&mut run, heading, out);
                    match src.and_then(|s| load(s)) {
                        Some(i) => {
                            let block = run.block(String::new(), Vec::new(), false, Some(i));
                            out.push(block);
                        }
                        None => {
                            if let Some(alt) = node.attribute("alt").filter(|a| !a.trim().is_empty()) {
                                run.text.push_str(&format!("[image: {}]", alt.trim()));
                                flush(&mut run, false, out);
                            }
                        }
                    }
                }
                // Link targets: the block this element starts in.
                let id = node.attribute("id").or_else(|| if name == "a" { node.attribute("name") } else { None });
                if holds {
                    holders.push(Vec::new());
                }
                if let Some(id) = id {
                    let key = (ctx.file.to_owned(), id.to_owned());
                    if let std::collections::hash_map::Entry::Vacant(v) = ctx.anchors.entry(key.clone()) {
                        v.insert((out.len(), out.len() + 1));
                        // This element, or the block element around it, ends the note.
                        if let Some(list) = holders.last_mut() {
                            list.push(key);
                        }
                    }
                }
                if name == "a" {
                    if let Some(link) = node.attribute("href").and_then(|h| classify(h, ctx)) {
                        run.mark();
                        ctx.links.push(link);
                        run.link = Some(ctx.links.len() - 1);
                        run.back = is_backlink(node);
                    }
                }
                if name == "br" && !run.text.is_empty() {
                    run.text.push('\n');
                }
                stack.push((node, true));
                let children: Vec<_> = node.children().collect();
                stack.extend(children.into_iter().rev().map(|c| (c, false)));
            }
            _ => {}
        }
    }
    flush(&mut run, heading, out);
}
