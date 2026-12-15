//! Reading time left in the chapter, shown next to the percent on the bar.

use crate::epub::Book;

/// Characters read per minute: 250 words of about 6 characters with the space.
const CHARS_PER_MINUTE: usize = 1500;

/// The characters of the book counted once (R49), so that a frame needs two look-ups, not a pass over the chapter.
#[derive(Default)]
pub struct Count {
    /// (`App.opened`, number of blocks) the sums are for.
    key: Option<(u32, usize)>,
    /// Characters before each block, and in all.
    sums: Vec<usize>,
    /// The blocks that start a chapter, except the first block.
    starts: Vec<usize>,
}

impl Count {
    /// Minutes left from block `top` to the end of its chapter, rounded up, at least 1. None: no book text there.
    pub fn minutes(&mut self, opened: u32, book: &Book, top: usize) -> Option<usize> {
        let key = (opened, book.blocks.len());
        if self.key != Some(key) {
            self.sums.clear();
            self.starts.clear();
            let mut sum = 0;
            self.sums.push(0);
            for (i, block) in book.blocks.iter().enumerate() {
                if block.chapter_start && i > 0 {
                    self.starts.push(i);
                }
                sum += block.text.chars().count();
                self.sums.push(sum);
            }
            self.key = Some(key);
        }
        if top >= book.blocks.len() {
            return None;
        }
        let end = self.starts.get(self.starts.partition_point(|&s| s <= top)).copied().unwrap_or(book.blocks.len());
        let chars = self.sums[end] - self.sums[top];
        (chars > 0).then(|| chars.div_ceil(CHARS_PER_MINUTE))
    }
}
