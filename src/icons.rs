//! Toolbar icons from the old html (`assets/icons`). Only their shape is used: the colour is set when drawn.

use eframe::egui::{self, Color32};

use crate::theme::{self, Colors};

/// Button box and drawn icon size in points (html 34 px and 18 px, times the interface size).
pub const BOX: f32 = 34.0 * theme::ZOOM;
const DRAWN: f32 = 18.0 * theme::ZOOM;

pub struct Icons {
    pub toc: egui::TextureHandle,
    pub bookmark: egui::TextureHandle,
    pub open: egui::TextureHandle,
    pub library: egui::TextureHandle,
    pub find: egui::TextureHandle,
    pub display: egui::TextureHandle,
    pub voice: egui::TextureHandle,
    /// The pronunciation list.
    pub pron: egui::TextureHandle,
    /// Read aloud buttons (html `TTS_IC`): the icon shows what a press does.
    pub play: egui::TextureHandle,
    pub pause: egui::TextureHandle,
    pub stop: egui::TextureHandle,
    /// Previous / next sentence.
    pub prev: egui::TextureHandle,
    pub next: egui::TextureHandle,
    /// The settings window button (design.md: gear C).
    pub gear: egui::TextureHandle,
    /// The theme button shows the current theme: dark, normal, bright.
    pub theme_dark: egui::TextureHandle,
    pub theme_normal: egui::TextureHandle,
    pub theme_bright: egui::TextureHandle,
    pub recent: egui::TextureHandle,
    /// Shown on the bookmark button after a press: bookmark added (solid) / not saved.
    pub bookmark_solid: egui::TextureHandle,
    pub err: egui::TextureHandle,
    /// The cross of the close box.
    pub close: egui::TextureHandle,
}

/// White with the PNG's transparency, so that a tint gives any colour.
fn texture(ctx: &egui::Context, name: &str, png: &[u8]) -> egui::TextureHandle {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map(|i| {
            let mut i = i.into_rgba8();
            for pixel in i.pixels_mut() {
                pixel.0 = [255, 255, 255, pixel.0[3]];
            }
            egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
        })
        .unwrap_or_else(|_| egui::ColorImage::filled([1, 1], Color32::TRANSPARENT));
    ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
}

macro_rules! icon {
    ($ctx:expr, $name:literal) => {
        texture($ctx, $name, include_bytes!(concat!("../assets/icons/", $name, ".png")))
    };
}

impl Icons {
    pub fn load(ctx: &egui::Context) -> Icons {
        Icons {
            toc: icon!(ctx, "toc"),
            bookmark: icon!(ctx, "bookmark"),
            open: icon!(ctx, "open"),
            library: icon!(ctx, "library"),
            find: icon!(ctx, "find"),
            display: icon!(ctx, "display"),
            voice: icon!(ctx, "voice"),
            pron: icon!(ctx, "pron"),
            play: icon!(ctx, "play"),
            pause: icon!(ctx, "pause"),
            stop: icon!(ctx, "stop"),
            prev: icon!(ctx, "prev"),
            next: icon!(ctx, "next"),
            gear: icon!(ctx, "gear"),
            theme_dark: icon!(ctx, "theme_dark"),
            theme_normal: icon!(ctx, "theme_normal"),
            theme_bright: icon!(ctx, "theme_bright"),
            recent: icon!(ctx, "recent"),
            bookmark_solid: icon!(ctx, "bookmark_solid"),
            err: icon!(ctx, "err"),
            close: icon!(ctx, "x"),
        }
    }
}

pub fn paint(painter: &egui::Painter, icon: &egui::TextureHandle, center: egui::Pos2, size: f32, ink: Color32) {
    let at = egui::Rect::from_center_size(center, egui::Vec2::splat(size));
    painter.image(icon.id(), at, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), ink);
}

/// A bar button that cannot be pressed now (html `#bar button:disabled`, `#bst`: 35 % ink, no hover, no tooltip, no click).
pub fn button_off(ui: &mut egui::Ui, icon: &egui::TextureHandle, colors: &Colors) -> egui::Rect {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(BOX), egui::Sense::hover());
    paint(ui.painter(), icon, rect.center(), DRAWN, colors.icon.gamma_multiply(0.35));
    rect
}

/// A bar button (html slice 8a): no border, a soft square under the pointer, accent while its panel is open.
/// `ink`: a colour of its own (the bookmark result).
pub fn button(ui: &mut egui::Ui, icon: &egui::TextureHandle, tip: &str, on: bool, ink: Option<Color32>, colors: &Colors) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(BOX), egui::Sense::click());
    let (fill, color) = if on {
        (theme::ACCENT.gamma_multiply(0.2), theme::ACCENT)
    } else if response.is_pointer_button_down_on() {
        (colors.fg.gamma_multiply(0.18), colors.icon_hot)
    } else if response.hovered() {
        (colors.fg.gamma_multiply(0.14), colors.icon_hot)
    } else {
        (Color32::TRANSPARENT, colors.icon)
    };
    ui.painter().rect_filled(rect, 8.0 * theme::ZOOM, fill);
    paint(ui.painter(), icon, rect.center(), DRAWN, ink.unwrap_or(color));
    response.on_hover_text(tip)
}
