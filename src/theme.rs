//! Solarized Dark as in the old html (`THEMES`, `apply`): colours and the egui style built from them.

use eframe::egui::{self, Color32, Stroke};

use crate::look;

const BG: [u8; 3] = [0x00, 0x2b, 0x36];
const FG: [u8; 3] = [0x93, 0xa1, 0xa1];
const UI: [u8; 3] = [0x07, 0x36, 0x42];
const LINK: [u8; 3] = [0xb5, 0x89, 0x00];
const BORDER: [u8; 3] = [0x0f, 0x4a, 0x58];
/// `--accent` and `--sol-red`.
pub const ACCENT: Color32 = Color32::from_rgb(0x2a, 0xa1, 0x98);
pub const RED: Color32 = Color32::from_rgb(0xdc, 0x32, 0x2f);
/// Text selection (`--sel`, `--selt`).
pub const SELECTION: Color32 = Color32::from_rgb(0x85, 0x99, 0x00);
pub const SELECTION_TEXT: Color32 = Color32::from_rgb(0x00, 0x2b, 0x36);
/// The search hit marked in the text (html `mark[data-hit]`).
pub const MARK: Color32 = Color32::from_rgb(0xb5, 0x89, 0x00);
pub const MARK_TEXT: Color32 = Color32::from_rgb(0x00, 0x2b, 0x36);
/// Interface size of the old html (`--us`): the bar and the panels, not the book or the start page.
pub const ZOOM: f32 = 1.2;

pub struct Colors {
    pub bg: Color32,
    pub ui: Color32,
    /// Book text, brightness applied.
    pub text: Color32,
    /// Labels, no brightness applied.
    pub fg: Color32,
    /// Book links, brightness applied.
    pub link: Color32,
    /// The theme's `--bd`, background brightness applied: chapter divider, start page borders.
    pub line: Color32,
    /// Borders of the bar and panels (`--bdu`: text colour 36 % into the panel colour).
    pub border: Color32,
    /// Separators in the bar and panels (`--sep`: 13 %).
    pub sep: Color32,
    /// Link colour as used on controls (no brightness).
    pub mark: Color32,
    /// Bar icons (`--ic`), and under the pointer (`--ich`).
    pub icon: Color32,
    pub icon_hot: Color32,
}

fn scale(c: [u8; 3], percent: f32) -> Color32 {
    let k = percent / 100.0;
    let f = |v: u8| (v as f32 * k).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c[0]), f(c[1]), f(c[2]))
}

/// CSS `color-mix(in srgb, a share, b)` for opaque colours.
pub fn blend(a: Color32, b: Color32, share: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 * share + y as f32 * (1.0 - share)).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// `text` and `back`: brightness in percent (html `S.b`, `S.bb`).
pub fn colors(text: f32, back: f32) -> Colors {
    let ui = scale(UI, back);
    let fg = Color32::from_rgb(FG[0], FG[1], FG[2]);
    Colors {
        bg: scale(BG, back),
        ui,
        text: scale(FG, text),
        fg,
        link: scale(LINK, text),
        line: scale(BORDER, back),
        border: blend(fg, ui, 0.36),
        sep: blend(fg, ui, 0.13),
        mark: Color32::from_rgb(LINK[0], LINK[1], LINK[2]),
        icon: blend(fg, Color32::WHITE, 0.45),
        icon_hot: blend(fg, Color32::WHITE, 0.05),
    }
}

/// The colours with the brightness the user has set.
pub fn now() -> Colors {
    colors(look::text(), look::back())
}

/// Makes every egui widget, popup and tooltip follow the theme. The theme is pinned to dark: `set_visuals`
/// styles only the current one, so a light Windows would otherwise show egui's light defaults.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let c = now();
    let mut v = egui::Visuals::dark();
    v.panel_fill = c.bg;
    v.window_fill = c.ui;
    v.window_stroke = Stroke::new(1.0, c.border);
    v.extreme_bg_color = c.bg;
    v.faint_bg_color = c.ui;
    v.hyperlink_color = c.link;
    v.warn_fg_color = RED;
    v.selection.bg_fill = SELECTION;
    v.selection.stroke = Stroke::new(1.0, SELECTION_TEXT);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = c.ui;
    w.noninteractive.weak_bg_fill = c.ui;
    w.noninteractive.bg_stroke = Stroke::new(1.0, c.sep);
    w.noninteractive.fg_stroke = Stroke::new(1.0, c.fg);
    for (state, fill, edge, ink) in [
        (&mut w.inactive, c.sep, c.border, c.fg),
        (&mut w.open, c.sep, c.border, c.fg),
        (&mut w.hovered, c.border, ACCENT, ACCENT),
        (&mut w.active, c.border, ACCENT, ACCENT),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = c.ui;
        state.bg_stroke = Stroke::new(1.0, edge);
        state.fg_stroke = Stroke::new(1.0, ink);
    }
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        for font in s.text_styles.values_mut() {
            if font.family == egui::FontFamily::Proportional {
                font.family = egui::FontFamily::Name("ui".into());
            }
        }
    });
}
