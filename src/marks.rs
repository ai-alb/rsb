//! Bookmark text: the first words at the bookmarked spot.

use crate::epub::Book;

/// Longest snippet, in characters.
const SNIPPET: usize = 90;

/// Text of block `top`, or of the next filled block just after it, cut at a word end.
pub fn snippet(book: &Book, top: usize) -> String {
    for block in book.blocks.iter().skip(top).take(6) {
        let text = block.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            continue;
        }
        if text.chars().count() <= SNIPPET {
            return text;
        }
        let cut: String = text.chars().take(SNIPPET).collect();
        let words = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head);
        return format!("{words}\u{2026}");
    }
    String::new()
}
