//! EPUB container: zip -> container.xml -> OPF spine -> plain text blocks.

use std::collections::HashMap;

use simplecss::StyleSheet;

use crate::contents;
use crate::css::{Align, Style};
use crate::walk::{self, Ctx};
use crate::pictures::{self, Picture};

/// Largest single unpacked entry accepted.
const MAX_ENTRY: usize = 32 << 20;

/// What the book's markup says about a link as a note call-out (html `fnIsRef`).
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Call {
    /// Nothing: the look of the text decides (`note::is_call_out`).
    #[default]
    Auto,
    /// `epub:type` or `role` says "noteref".
    Yes,
    /// The target id looks like a note's (`fn3`, `note-2`); a short link only.
    Id,
    /// The link or its parent has a note-like class (`footnote`, `fnref`); a short link only.
    Class,
    /// Not a call-out: a back-link, or a link inside a note, a list item with an id, or a nav.
    No,
}

/// A stretch of a block's text with one link and style. Byte range of `Block::text`.
pub struct Span {
    pub start: usize,
    pub end: usize,
    /// Index into `Book::links`.
    pub link: Option<usize>,
    pub style: Style,
    /// The book marks this link as the way back from a note (`epub:type` or `role` "backlink").
    pub back: bool,
    /// What the markup says about a note call-out.
    pub call: Call,
}

/// Where a link goes. `Anchor` only lives while the book is read; `open` turns it into `Block` or `Dead`.
pub enum Link {
    Url(String),
    Anchor { file: String, frag: String },
    /// Blocks `start..end` of `Book::blocks`: the target and, for a note, the rest of the element it sits in.
    Block(usize, usize),
    /// Target not in the book.
    Dead,
}

pub struct Block {
    pub text: String,
    pub spans: Vec<Span>,
    pub heading: bool,
    /// First block of a spine file.
    pub chapter_start: bool,
    /// Index into `Book::pictures`; `text` is then empty.
    pub picture: Option<usize>,
    pub align: Align,
    /// First line indent, body em.
    pub indent: f32,
    /// Text size relative to the body text.
    pub scale: f32,
    /// Margin above from the book's CSS, body em.
    pub space: f32,
}

/// A contents entry: its title, nesting depth and the block it leads to.
pub struct TocEntry {
    pub title: String,
    pub level: u8,
    pub block: usize,
}

pub struct Book {
    pub title: String,
    /// The cover file's bytes, if the book has a JPEG or PNG one.
    pub cover: Option<Vec<u8>>,
    pub blocks: Vec<Block>,
    pub pictures: Vec<Picture>,
    pub links: Vec<Link>,
    /// Contents list in book order (empty when the book has none).
    pub toc: Vec<TocEntry>,
    /// Chapters that could not be read or parsed.
    pub failed: usize,
    /// Spine position of each chapter in `blocks`, in order (a spine file with nothing to show is no chapter).
    pub spine: Vec<usize>,
    /// Number of the first chapter in `blocks` within the whole book: 0 unless `partial`.
    pub first_chapter: usize,
    /// Only the chapters around the saved place were read; the whole book follows (`load.rs`).
    pub partial: bool,
}

/// Spine files read on each side of the saved one before the rest of the book.
const AROUND: usize = 3;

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

pub fn parse(xml: &str) -> Option<roxmltree::Document<'_>> {
    let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    roxmltree::Document::parse_with_options(xml, opts).ok()
}

/// Joins an href from the OPF with the OPF folder; drops the fragment, undoes %XX.
pub fn resolve(base: &str, href: &str) -> String {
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

/// Reads a book. `near` = (spine position, chapter number) of the saved place: only the files around it are read, and
/// the result is `partial`. A short book, or a place that no longer fits the file, gives the whole book.
pub fn open(data: &[u8], near: Option<(usize, usize)>) -> Result<Book, &'static str> {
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

    let items: Vec<roxmltree::Node> = opf.descendants().filter(|n| n.tag_name().name() == "itemref").collect();
    let near = near.filter(|_| items.len() > 2 * AROUND + 1);
    let window = near.map_or(0..items.len(), |(at, _)| at.saturating_sub(AROUND).min(items.len())..at.saturating_add(AROUND + 1).min(items.len()));
    let mut book = Book {
        title,
        cover: None,
        blocks: Vec::new(),
        pictures: Vec::new(),
        links: Vec::new(),
        toc: Vec::new(),
        failed: 0,
        spine: Vec::new(),
        first_chapter: 0,
        partial: near.is_some(),
    };
    let mut anchors: HashMap<(String, String), (usize, usize)> = HashMap::new();
    // Zip path -> picture index, so a repeated picture is stored once.
    let mut seen: HashMap<String, Option<usize>> = HashMap::new();
    // Every style sheet of the book, read and parsed once.
    let css: HashMap<String, String> = manifest
        .values()
        .filter(|href| href.to_ascii_lowercase().ends_with(".css"))
        .filter_map(|href| {
            let path = resolve(base, href);
            let text = zip.text(&path)?;
            Some((path, text))
        })
        .collect();
    let sheets: HashMap<&str, StyleSheet> = css.iter().map(|(path, text)| (path.as_str(), StyleSheet::parse(text))).collect();
    for (position, item) in items.iter().enumerate().take(window.end).skip(window.start) {
        let path = item.attribute("idref").and_then(|id| manifest.get(id)).map(|href| resolve(base, href));
        let chapter = path
            .as_deref()
            .and_then(|p| zip.text(p))
            // XHTML 1.1 files use this entity without defining it in the file.
            .map(|x| x.replace("&nbsp;", "&#160;"));
        let dir = path.as_deref().and_then(|p| p.rsplit_once('/')).map_or("", |(d, _)| d);
        // Not well-formed (a bare `&`, an HTML entity): once more with the `&` signs repaired (R52, html reads it as `text/html`).
        let first = chapter.as_deref().and_then(parse);
        let fixed: Option<String>;
        let parsed = if first.is_some() {
            first
        } else {
            fixed = chapter.as_deref().map(crate::entities::repair);
            fixed.as_deref().and_then(parse)
        };
        match parsed {
            Some(doc) => {
                if let Some(body) = doc.descendants().find(|n| n.tag_name().name() == "body") {
                    let start = book.blocks.len();
                    let pictures = &mut book.pictures;
                    let file = path.as_deref().unwrap_or("");
                    let own: String = doc.descendants().filter(|n| n.tag_name().name() == "style").filter_map(|n| n.text()).collect();
                    let own = StyleSheet::parse(&own);
                    let mut used: Vec<&StyleSheet> = doc
                        .descendants()
                        .filter(|n| n.tag_name().name() == "link" && n.attribute("rel").is_some_and(|r| r.eq_ignore_ascii_case("stylesheet")))
                        .filter_map(|n| sheets.get(resolve(dir, n.attribute("href")?).as_str()))
                        .collect();
                    used.push(&own);
                    let mut ctx = Ctx { file, dir, anchors: &mut anchors, links: &mut book.links, sheets: &used };
                    walk::blocks(
                        body,
                        &mut book.blocks,
                        &mut |src| {
                            let file = resolve(dir, src);
                            *seen.entry(file).or_insert_with_key(|file| {
                                let picture = pictures::probe(zip.bytes(file)?)?;
                                pictures.push(picture);
                                Some(pictures.len() - 1)
                            })
                        },
                        &mut ctx,
                    );
                    if let Some(first) = book.blocks.get_mut(start) {
                        first.chapter_start = true;
                        book.spine.push(position);
                        // A link to the file itself, or with an unknown id, lands at its start.
                        anchors.entry((file.to_owned(), String::new())).or_insert((start, start + 1));
                    }
                }
            }
            None => book.failed += 1,
        }
    }
    // EPUB 3 marks the cover item; EPUB 2 names it in a `meta`. Else the first picture.
    let marked = opf.descendants().filter(|n| n.tag_name().name() == "item").find(|n| n.attribute("properties").is_some_and(|p| p.split_whitespace().any(|p| p == "cover-image"))).and_then(|n| n.attribute("href"));
    let named = opf
        .descendants()
        .find(|n| n.tag_name().name() == "meta" && n.attribute("name") == Some("cover"))
        .and_then(|n| n.attribute("content"))
        .and_then(|id| manifest.get(id).copied());
    book.cover = marked
        .or(named)
        .and_then(|href| zip.bytes(&resolve(base, href)))
        .and_then(pictures::probe)
        .map(|p| p.data)
        .or_else(|| book.pictures.first().map(|p| p.data.clone()));
    // The chapters before the window are not counted here: the saved chapter number gives the first one's.
    if let Some((at, chapter)) = near.filter(|_| window.start > 0) {
        match book.spine.iter().position(|&s| s == at).and_then(|k| chapter.checked_sub(k)) {
            Some(first) => book.first_chapter = first,
            None => return open(data, None),
        }
    }
    if book.blocks.is_empty() && book.partial {
        return open(data, None);
    }
    if book.blocks.is_empty() {
        return Err("Nothing readable in this book.");
    }
    let len = book.blocks.len();
    let last = len - 1;
    for link in &mut book.links {
        let target = match &*link {
            Link::Anchor { file, frag } => Some(anchors.get(&(file.clone(), frag.clone())).or_else(|| anchors.get(&(file.clone(), String::new()))).copied()),
            _ => None,
        };
        if let Some(target) = target {
            *link = target.map_or(Link::Dead, |(b, e)| {
                let b = b.min(last);
                Link::Block(b, e.max(b + 1).min(len))
            });
        }
    }
    let raw = contents::read(&opf, base, &|path| zip.text(path));
    book.toc = raw
        .into_iter()
        .filter_map(|r| {
            let (block, _) = *anchors.get(&(r.file.clone(), r.frag)).or_else(|| anchors.get(&(r.file, String::new())))?;
            Some(TocEntry { title: r.title, level: r.level, block: block.min(last) })
        })
        .collect();
    Ok(book)
}
