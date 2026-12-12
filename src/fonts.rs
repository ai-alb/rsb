//! CJK fallback: Noto Sans CJK from the Windows fonts folder, loaded only when a book needs it.
//! No other system fallback (design decision); missing files are skipped silently.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;

const FILES: [&str; 4] = [
    "NotoSansSC-Regular.otf",
    "NotoSansTC-Regular.otf",
    "NotoSansJP-Regular.otf",
    "NotoSansKR-Regular.otf",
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

/// Adds the installed Noto files behind egui's own fonts. False if none was found.
pub fn load_cjk(ctx: &egui::Context) -> bool {
    let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    let mut fonts = egui::FontDefinitions::default();
    let mut found = false;
    for file in FILES {
        let Ok(bytes) = std::fs::read(dir.join(file)) else { continue };
        fonts.font_data.insert(file.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push(file.to_owned());
        }
        found = true;
    }
    if found {
        ctx.set_fonts(fonts);
    }
    found
}
