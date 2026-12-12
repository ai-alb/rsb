//! EPUB container: zip -> container.xml -> OPF spine -> plain text blocks.

use std::collections::HashMap;

use crate::pictures::{self, Picture};

/// Largest single unpacked entry accepted.
const MAX_ENTRY: usize = 32 << 20;

pub struct Block {
    pub text: String,
    pub heading: bool,
    /// First block of a spine file.
    pub chapter_start: bool,
    /// Index into `Book::pictures`; `text` is then empty.
    pub picture: Option<usize>,
}

pub struct Book {
    pub title: String,
    pub blocks: Vec<Block>,
    pub pictures: Vec<Picture>,
    /// Chapters that could not be read or parsed.
    pub failed: usize,
}

struct Entry {
    method: u16,
    size: usize,
    offset: usize,
}

struct Zip<'a> {
    data: &'a [u8],
    entries: HashMap<String, Entry>,
}

fn u16_at(d: &[u8], at: usize) -> Option<usize> {
    let b = d.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]) as usize)
}

fn u32_at(d: &[u8], at: usize) -> Option<usize> {
    let b = d.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

impl<'a> Zip<'a> {
    fn new(data: &'a [u8]) -> Option<Self> {
        // End record: 22 bytes plus a comment of at most 65535 bytes.
        let last = data.len().checked_sub(22)?;
        let first = last.saturating_sub(0xFFFF);
        let end = (first..=last).rev().find(|&i| data[i..].starts_with(b"PK\x05\x06"))?;
        let count = u16_at(data, end + 10)?;
        let mut at = u32_at(data, end + 16)?;
        let mut entries = HashMap::new();
        for _ in 0..count {
            if !data.get(at..)?.starts_with(b"PK\x01\x02") {
                return None;
            }
            let method = u16_at(data, at + 10)? as u16;
            let size = u32_at(data, at + 20)?;
            let name_len = u16_at(data, at + 28)?;
            let extra_len = u16_at(data, at + 30)?;
            let comment_len = u16_at(data, at + 32)?;
            let offset = u32_at(data, at + 42)?;
            let name = data.get(at + 46..at + 46 + name_len)?;
            entries.insert(String::from_utf8_lossy(name).into_owned(), Entry { method, size, offset });
            at += 46 + name_len + extra_len + comment_len;
        }
        Some(Self { data, entries })
    }

    fn text(&self, name: &str) -> Option<String> {
        self.bytes(name).map(|b| decode(&b))
    }

    fn bytes(&self, name: &str) -> Option<Vec<u8>> {
        let e = self.entries.get(name)?;
        if !self.data.get(e.offset..)?.starts_with(b"PK\x03\x04") {
            return None;
        }
        let skip = u16_at(self.data, e.offset + 26)? + u16_at(self.data, e.offset + 28)?;
        let start = e.offset.checked_add(30 + skip)?;
        let raw = self.data.get(start..start.checked_add(e.size)?)?;
        let bytes = match e.method {
            0 => raw.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(raw, MAX_ENTRY).ok()?,
            _ => return None,
        };
        Some(bytes)
    }
}

/// UTF-8 (with or without BOM) or UTF-16 with BOM.
fn decode(b: &[u8]) -> String {
    let utf16 = |rest: &[u8], f: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| f([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match b {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(b).into_owned(),
    }
}

fn parse(xml: &str) -> Option<roxmltree::Document<'_>> {
    let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    roxmltree::Document::parse_with_options(xml, opts).ok()
}

/// Joins an href from the OPF with the OPF folder; drops the fragment, undoes %XX.
fn resolve(base: &str, href: &str) -> String {
    let href = href.split('#').next().unwrap_or("");
    let b = href.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    let href = String::from_utf8_lossy(&out);
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    for p in href.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(p),
        }
    }
    parts.join("/")
}

fn flush(text: &mut String, heading: bool, out: &mut Vec<Block>) {
    let t = text.trim_matches(|c: char| c.is_ascii_whitespace());
    if !t.is_empty() {
        out.push(Block { text: t.to_owned(), heading, chapter_start: false, picture: None });
    }
    text.clear();
}

/// Document-order walk without recursion (a deeply nested file must not overflow the stack).
fn blocks(body: roxmltree::Node, out: &mut Vec<Block>, load: &mut dyn FnMut(&str) -> Option<usize>) {
    use roxmltree::NodeType;
    let mut text = String::new();
    let mut heading = false;
    let mut stack = vec![(body, false)];
    while let Some((node, closing)) = stack.pop() {
        match node.node_type() {
            NodeType::Text => {
                for c in node.text().unwrap_or("").chars() {
                    if !c.is_ascii_whitespace() {
                        text.push(c);
                    } else if !text.is_empty() && !text.ends_with(' ') && !text.ends_with('\n') {
                        text.push(' ');
                    }
                }
            }
            NodeType::Element => {
                let name = node.tag_name().name();
                if matches!(name, "script" | "style") {
                    continue;
                }
                // <img src>, and <image href> inside SVG (common for covers).
                if matches!(name, "img" | "image") && !closing {
                    let src = node
                        .attribute("src")
                        .or_else(|| node.attribute(("http://www.w3.org/1999/xlink", "href")))
                        .or_else(|| node.attribute("href"));
                    flush(&mut text, heading, out);
                    match src.and_then(|s| load(s)) {
                        Some(i) => out.push(Block { text: String::new(), heading: false, chapter_start: false, picture: Some(i) }),
                        None => {
                            if let Some(alt) = node.attribute("alt").filter(|a| !a.trim().is_empty()) {
                                text.push_str(&format!("[image: {}]", alt.trim()));
                                flush(&mut text, false, out);
                            }
                        }
                    }
                }
                let is_heading = matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
                let is_block = is_heading
                    || matches!(name, "p" | "div" | "li" | "tr" | "blockquote" | "section" | "pre" | "hr" | "table" | "ul" | "ol" | "figure" | "figcaption" | "dt" | "dd");
                if is_block {
                    flush(&mut text, heading, out);
                    heading = is_heading && !closing;
                }
                if name == "br" && !closing && !text.is_empty() {
                    text.push('\n');
                }
                if !closing {
                    stack.push((node, true));
                    let children: Vec<_> = node.children().collect();
                    stack.extend(children.into_iter().rev().map(|c| (c, false)));
                }
            }
            _ => {}
        }
    }
    flush(&mut text, heading, out);
}

pub fn open(data: &[u8]) -> Result<Book, &'static str> {
    let zip = Zip::new(data).ok_or("Not a readable EPUB (zip) file.")?;
    let container = zip.text("META-INF/container.xml").ok_or("container.xml is missing.")?;
    let container = parse(&container).ok_or("container.xml is broken.")?;
    let opf_path = container
        .descendants()
        .find(|n| n.tag_name().name() == "rootfile")
        .and_then(|n| n.attribute("full-path"))
        .ok_or("No package file listed.")?;
    let opf = zip.text(opf_path).ok_or("Package file is missing.")?;
    let opf = parse(&opf).ok_or("Package file is broken.")?;
    let base = opf_path.rsplit_once('/').map_or("", |(dir, _)| dir);

    let title = opf
        .descendants()
        .find(|n| n.tag_name().name() == "title")
        .and_then(|n| n.text())
        .unwrap_or("")
        .trim()
        .to_owned();
    let manifest: HashMap<&str, &str> = opf
        .descendants()
        .filter(|n| n.tag_name().name() == "item")
        .filter_map(|n| Some((n.attribute("id")?, n.attribute("href")?)))
        .collect();

    let mut book = Book { title, blocks: Vec::new(), pictures: Vec::new(), failed: 0 };
    // Zip path -> picture index, so a repeated picture is stored once.
    let mut seen: HashMap<String, Option<usize>> = HashMap::new();
    for item in opf.descendants().filter(|n| n.tag_name().name() == "itemref") {
        let path = item.attribute("idref").and_then(|id| manifest.get(id)).map(|href| resolve(base, href));
        let chapter = path
            .as_deref()
            .and_then(|p| zip.text(p))
            // XHTML 1.1 files use this entity without defining it in the file.
            .map(|x| x.replace("&nbsp;", "&#160;"));
        let dir = path.as_deref().and_then(|p| p.rsplit_once('/')).map_or("", |(d, _)| d);
        match chapter.as_deref().and_then(parse) {
            Some(doc) => {
                if let Some(body) = doc.descendants().find(|n| n.tag_name().name() == "body") {
                    let start = book.blocks.len();
                    let pictures = &mut book.pictures;
                    blocks(body, &mut book.blocks, &mut |src| {
                        let file = resolve(dir, src);
                        *seen.entry(file).or_insert_with_key(|file| {
                            let picture = pictures::probe(zip.bytes(file)?)?;
                            pictures.push(picture);
                            Some(pictures.len() - 1)
                        })
                    });
                    if let Some(first) = book.blocks.get_mut(start) {
                        first.chapter_start = true;
                    }
                }
            }
            None => book.failed += 1,
        }
    }
    if book.blocks.is_empty() {
        return Err("Nothing readable in this book.");
    }
    Ok(book)
}
