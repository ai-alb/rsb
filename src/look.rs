//! Display settings the user changes in the panel (html `S`). Held in statics: the layout code reads them by function,
//! so no call has to pass them along. Written only by `display.rs` and `settings.rs`.

use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub const COUNT: usize = 9;
/// Index of each setting in `snapshot`.
pub const WIDTH: usize = 0;
pub const TEXT: usize = 1;
pub const BACK: usize = 2;
pub const LINE: usize = 3;
pub const PARAGRAPH: usize = 4;
pub const ALIGN: usize = 5;
/// Font of the book text: index into `fonts::NAMES`.
pub const FONT: usize = 6;
/// The theme the top bar button shows (html `S.t`): index into `THEMES`. Brightness is set with it, then changes freely.
pub const THEME: usize = 7;
/// White behind pictures (html `S.ib`, CSS 1854): 1 = on. Only transparent pixels show it; pictures are never inverted.
pub const IMAGE: usize = 8;
/// The three themes of the html (`THEMES` solar, sol2, sol3): name, text and background brightness in percent.
pub const THEMES: [(&str, f32, f32); 3] = [("Dark", 65.0, 20.0), ("Normal", 70.0, 55.0), ("Bright", 80.0, 60.0)];

/// Database keys, in the same order.
pub const KEYS: [&str; COUNT] = ["page_width", "text_pct", "back_pct", "line", "paragraph", "align", "font", "theme", "image_white"];
/// Defaults of the old html (`DEF`): page width 960, text 80 %, background 60 % (Bright), line 1.6, paragraph 0.8 em, justified.
const DEFAULT: [f32; COUNT] = [960.0, 80.0, 60.0, 1.6, 0.8, 2.0, 0.0, 2.0, 1.0];
const RANGE: [(f32, f32); COUNT] = [(400.0, 1600.0), (30.0, 100.0), (20.0, 100.0), (1.0, 3.0), (0.0, 3.0), (0.0, 2.0), (0.0, 6.0), (0.0, 2.0), (0.0, 1.0)];
/// Page width minus the side padding of the old html (2 x 28 px) is the text column.
const SIDE: f32 = 56.0;

struct Value(AtomicU32);

impl Value {
    const fn new(v: f32) -> Value {
        Value(AtomicU32::new(v.to_bits()))
    }

    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }

    fn put(&self, v: f32) {
        self.0.store(v.to_bits(), Relaxed);
    }
}

static VALUES: [Value; COUNT] = [
    Value::new(DEFAULT[WIDTH]),
    Value::new(DEFAULT[TEXT]),
    Value::new(DEFAULT[BACK]),
    Value::new(DEFAULT[LINE]),
    Value::new(DEFAULT[PARAGRAPH]),
    Value::new(DEFAULT[ALIGN]),
    Value::new(DEFAULT[FONT]),
    Value::new(DEFAULT[THEME]),
    Value::new(DEFAULT[IMAGE]),
];

/// Body text alignment (html `sa`): the book's own, left, or justified.
#[derive(Clone, Copy, PartialEq)]
pub enum Alignment {
    Book = 0,
    Left = 1,
    Justified = 2,
}

pub fn snapshot() -> [f32; COUNT] {
    std::array::from_fn(|i| VALUES[i].get())
}

/// Sets one value, kept inside its range. Not a number: ignored.
pub fn set(i: usize, v: f32) {
    if v.is_finite() {
        let (low, high) = RANGE[i];
        VALUES[i].put(v.clamp(low, high));
    }
}

pub fn set_all(values: &[f32; COUNT]) {
    for (i, v) in values.iter().enumerate() {
        set(i, *v);
    }
}

pub fn reset() {
    set_all(&DEFAULT);
}

pub fn range(i: usize) -> RangeInclusive<f32> {
    RANGE[i].0..=RANGE[i].1
}

/// Text column at the base text size, in points.
pub fn column() -> f32 {
    VALUES[WIDTH].get() - SIDE
}

/// Text and background brightness in percent.
pub fn text() -> f32 {
    VALUES[TEXT].get()
}

pub fn back() -> f32 {
    VALUES[BACK].get()
}

/// Line height as a multiple of the text size.
pub fn line() -> f32 {
    VALUES[LINE].get()
}

/// Space between paragraphs in em.
pub fn paragraph() -> f32 {
    VALUES[PARAGRAPH].get()
}

pub fn align() -> Alignment {
    match VALUES[ALIGN].get().round() as i32 {
        0 => Alignment::Book,
        1 => Alignment::Left,
        _ => Alignment::Justified,
    }
}

/// Index of the book font in `fonts::NAMES` (html `S.f`): 0 = book default.
pub fn font() -> usize {
    VALUES[FONT].get().round().clamp(0.0, 6.0) as usize
}

/// Pictures get a white background (shows through transparent pixels).
pub fn white_images() -> bool {
    VALUES[IMAGE].get() >= 0.5
}

/// Index of the theme in `THEMES` the bar button shows.
pub fn theme() -> usize {
    VALUES[THEME].get().round().clamp(0.0, 2.0) as usize
}

/// Goes to theme `i`: its name and its brightness (html: a click on the theme button).
pub fn set_theme(i: usize) {
    let i = i.min(THEMES.len() - 1);
    set(THEME, i as f32);
    set(TEXT, THEMES[i].1);
    set(BACK, THEMES[i].2);
}
