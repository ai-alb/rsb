//! Reading time left in the chapter, shown next to the percent on the bar.

use crate::epub::Book;

/// Characters read per minute: 250 words of about 6 characters with the space.
const CHARS_PER_MINUTE: usize = 1500;

/// Minutes left from block `top` to the end of its chapter, rounded up, at least 1. None: no book text there.
pub fn minutes(book: &Book, top: usize) -> Option<usize> {
    let rest = book.blocks.get(top..)?;
    let end = rest.iter().skip(1).position(|b| b.chapter_start).map_or(rest.len(), |n| n + 1);
    let chars: usize = rest[..end].iter().map(|b| b.text.chars().count()).sum();
    (chars > 0).then(|| chars.div_ceil(CHARS_PER_MINUTE))
}
