//! Fonts from the Windows fonts folder: Georgia for text, Segoe UI behind it; symbol fonts behind it; Noto Sans CJK only when a book needs it.
//! No other system fallback for CJK (design decision).

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;

const FILES: [&str; 4] = [
    "NotoSansSC-Regular.otf",
    "NotoSansTC-Regular.otf",
    "NotoSansJP-Regular.otf",
    "NotoSansKR-Regular.otf",
];

/// Symbols (arrows, ornaments, dingbats) missing in Segoe UI; tried in this order.
const SYMBOLS: [&str; 3] = ["NotoSansSymbols2-Regular.ttf", "NotoSansSymbols-Regular.ttf", "seguisym.ttf"];

pub fn needs_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c,
            '\u{1100}'..='\u{11FF}'
            | '\u{2E80}'..='\u{9FFF}'
            | '\u{AC00}'..='\u{D7AF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FF00}'..='\u{FFEF}'
            | '\u{20000}'..='\u{3FFFF}')
    })
}

/// Georgia, then Segoe UI (Windows system fonts), egui's own fonts behind it, then the symbol
/// fonts, then the Noto CJK files if asked for. Missing files are skipped. True if a CJK file was added.
pub fn load(ctx: &egui::Context, cjk: bool) -> bool {
    let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |file: &str, first: bool| {
        let Ok(bytes) = std::fs::read(dir.join(file)) else { return false };
        fonts.font_data.insert(file.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
        let list = fonts.families.entry(egui::FontFamily::Proportional).or_default();
        if first {
            list.insert(0, file.to_owned());
        } else {
            list.push(file.to_owned());
        }
        true
    };
    add("segoeui.ttf", true);
    add("georgia.ttf", true);   // book text, as the html default (Georgia); Segoe UI behind it
    for file in SYMBOLS {
        add(file, false);
    }
    let mut found = false;
    if cjk {
        for file in FILES {
            found |= add(file, false);
        }
    }
    // Interface faces (html: system-ui for the panels, Palatino for the title). Each falls back to everything
    // above, so the family always exists.
    for (name, file, spare) in [("ui", "segoeui.ttf", "segoeui.ttf"), ("uib", "seguisb.ttf", "segoeuib.ttf"), ("title", "palab.ttf", "georgiab.ttf")] {
        let mut list = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
        for file in [spare, file] {
            if !fonts.font_data.contains_key(file) {
                let Ok(bytes) = std::fs::read(dir.join(file)) else { continue };
                fonts.font_data.insert(file.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
            }
            list.insert(0, file.to_owned());
        }
        fonts.families.insert(egui::FontFamily::Name(name.into()), list);
    }
    // Bold and italic faces for book CSS; each falls back to everything above, so the family always exists.
    for (name, file) in [("b", "georgiab.ttf"), ("i", "georgiai.ttf"), ("bi", "georgiaz.ttf")] {
        let mut list = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            fonts.font_data.insert(file.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
            list.insert(0, file.to_owned());
        }
        fonts.families.insert(egui::FontFamily::Name(name.into()), list);
    }
    ctx.set_fonts(fonts);
    found
}
