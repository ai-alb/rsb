//! Fonts from the Windows fonts folder: the chosen book font (Georgia by default) for text, Segoe UI behind it; symbol fonts behind it; Noto Sans CJK only when a book needs it.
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

/// The font list of the display settings (html `FONTS`). 0 = book default = Georgia, as the html.
pub const NAMES: [&str; 7] = ["Book default", "Georgia", "Palatino", "Times New Roman", "Sans-serif", "Verdana", "Monospace"];

/// Windows files of each choice from 1 up: regular, bold, italic, bold italic.
const FACES: [[&str; 4]; 6] = [
    ["georgia.ttf", "georgiab.ttf", "georgiai.ttf", "georgiaz.ttf"],
    ["pala.ttf", "palab.ttf", "palai.ttf", "palabi.ttf"],
    ["times.ttf", "timesbd.ttf", "timesi.ttf", "timesbi.ttf"],
    ["segoeui.ttf", "segoeuib.ttf", "segoeuii.ttf", "segoeuiz.ttf"],
    ["verdana.ttf", "verdanab.ttf", "verdanai.ttf", "verdanaz.ttf"],
    ["consola.ttf", "consolab.ttf", "consolai.ttf", "consolaz.ttf"],
];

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

/// The book font `choice` (index in `NAMES`), then Segoe UI (Windows system fonts), egui's own fonts behind it, then the
/// symbol fonts, then the Noto CJK files if asked for. Missing files are skipped. True if a CJK file was added.
/// egui makes new fonts active at the start of the next frame.
pub fn load(ctx: &egui::Context, cjk: bool, choice: usize) -> bool {
    let faces = FACES[choice.saturating_sub(1).min(FACES.len() - 1)];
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
    add(faces[0], true);   // book text; Segoe UI behind it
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
    for (name, file) in [("b", faces[1]), ("i", faces[2]), ("bi", faces[3])] {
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
