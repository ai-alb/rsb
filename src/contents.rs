//! The contents list of a book: the EPUB 3 nav document, else the EPUB 2 NCX file.

use roxmltree::{Document, Node};

use crate::epub::{parse, resolve};

/// One entry as written in the book: where it points is still a file and an id.
pub struct Raw {
    pub title: String,
    pub level: u8,
    pub file: String,
    pub frag: String,
}

/// Deepest nesting kept.
const DEPTH: u8 = 8;

/// Reads the contents list of the package `opf`. `text` gives a file of the zip by its path.
pub fn read(opf: &Document, base: &str, text: &dyn Fn(&str) -> Option<String>) -> Vec<Raw> {
    let items = || opf.descendants().filter(|n| n.tag_name().name() == "item");
    let load = |href: &str| {
        let path = resolve(base, href);
        let xml = text(&path)?.replace("&nbsp;", "&#160;");
        // Not well-formed: once more with the `&` signs repaired (R52).
        let xml = if parse(&xml).is_some() { xml } else { crate::entities::repair(&xml) };
        Some((path, xml))
    };
    // EPUB 3.
    let nav = items().find(|n| n.attribute("properties").is_some_and(|p| p.split_whitespace().any(|p| p == "nav"))).and_then(|n| n.attribute("href"));
    if let Some((path, xml)) = nav.and_then(&load) {
        if let Some(doc) = parse(&xml) {
            let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
            let list = from_nav(&doc, dir);
            if !list.is_empty() {
                return list;
            }
        }
    }
    // EPUB 2: the item the spine names, else the item with the NCX type.
    let named = opf.descendants().find(|n| n.tag_name().name() == "spine").and_then(|n| n.attribute("toc"));
    let ncx = items()
        .find(|n| named.is_some() && n.attribute("id") == named)
        .or_else(|| items().find(|n| n.attribute("media-type") == Some("application/x-dtbncx+xml")))
        .and_then(|n| n.attribute("href"));
    if let Some((path, xml)) = ncx.and_then(&load) {
        if let Some(doc) = parse(&xml) {
            let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
            return from_ncx(&doc, dir);
        }
    }
    Vec::new()
}

/// All text under `n`, white space folded to single spaces.
fn text_of(n: Node) -> String {
    let all: String = n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect();
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn target(dir: &str, href: &str) -> (String, String) {
    let frag = href.split_once('#').map_or("", |(_, f)| f);
    (resolve(dir, href), frag.to_owned())
}

fn from_nav(doc: &Document, dir: &str) -> Vec<Raw> {
    let mut out = Vec::new();
    let toc = doc.descendants().find(|n| {
        n.tag_name().name() == "nav" && n.attributes().any(|a| a.name() == "type" && a.value().split_whitespace().any(|v| v == "toc"))
    });
    if let Some(ol) = toc.and_then(|n| n.children().find(|c| c.tag_name().name() == "ol")) {
        nav_list(ol, 0, dir, &mut out);
    }
    out
}

fn nav_list(ol: Node, level: u8, dir: &str, out: &mut Vec<Raw>) {
    for li in ol.children().filter(|c| c.tag_name().name() == "li") {
        if let Some(label) = li.children().find(|c| matches!(c.tag_name().name(), "a" | "span")) {
            let title = text_of(label);
            if let (false, Some(href)) = (title.is_empty(), label.attribute("href")) {
                let (file, frag) = target(dir, href);
                out.push(Raw { title, level, file, frag });
            }
        }
        if level < DEPTH {
            for sub in li.children().filter(|c| c.tag_name().name() == "ol") {
                nav_list(sub, level + 1, dir, out);
            }
        }
    }
}

fn from_ncx(doc: &Document, dir: &str) -> Vec<Raw> {
    let mut out = Vec::new();
    if let Some(map) = doc.descendants().find(|n| n.tag_name().name() == "navMap") {
        ncx_list(map, 0, dir, &mut out);
    }
    out
}

fn ncx_list(parent: Node, level: u8, dir: &str, out: &mut Vec<Raw>) {
    for point in parent.children().filter(|c| c.tag_name().name() == "navPoint") {
        let title = point.children().find(|c| c.tag_name().name() == "navLabel").map(text_of).unwrap_or_default();
        let src = point.children().find(|c| c.tag_name().name() == "content").and_then(|c| c.attribute("src"));
        if let (false, Some(src)) = (title.is_empty(), src) {
            let (file, frag) = target(dir, src);
            out.push(Raw { title, level, file, frag });
        }
        if level < DEPTH {
            ncx_list(point, level + 1, dir, out);
        }
    }
}
