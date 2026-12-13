//! Solarized Dark as in the old html (`THEMES`, `apply`). Brightness scales the colours.

use eframe::egui::Color32;

const BG: [u8; 3] = [0x00, 0x2b, 0x36];
const FG: [u8; 3] = [0x93, 0xa1, 0xa1];
const UI: [u8; 3] = [0x07, 0x36, 0x42];
const LINK: [u8; 3] = [0xb5, 0x89, 0x00];
const BORDER: [u8; 3] = [0x0f, 0x4a, 0x58];
/// Text selection (`--sel`, `--selt`).
pub const SELECTION: Color32 = Color32::from_rgb(0x85, 0x99, 0x00);
pub const SELECTION_TEXT: Color32 = Color32::from_rgb(0x00, 0x2b, 0x36);

pub struct Colors {
    pub bg: Color32,
    pub ui: Color32,
    /// Book text, brightness applied.
    pub text: Color32,
    /// Labels, no brightness applied.
    pub fg: Color32,
    pub link: Color32,
    /// Chapter divider (`--bd`), background brightness applied.
    pub line: Color32,
}

fn mix(c: [u8; 3], percent: f32) -> Color32 {
    let k = percent / 100.0;
    let f = |v: u8| (v as f32 * k).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c[0]), f(c[1]), f(c[2]))
}

/// `text` and `back`: brightness in percent (html `S.b`, `S.bb`).
pub fn colors(text: f32, back: f32) -> Colors {
    Colors { bg: mix(BG, back), ui: mix(UI, back), text: mix(FG, text), fg: Color32::from_rgb(FG[0], FG[1], FG[2]), link: mix(LINK, text), line: mix(BORDER, back) }
}
