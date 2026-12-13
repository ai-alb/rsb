//! Toolbar icons: white PNGs from the old html, one normal and one hover image each (`assets/icons`).

use eframe::egui;

/// Drawn size in points (the PNGs are twice as large).
const DRAWN: f32 = 22.0;
/// Button box in points.
const BOX: f32 = 34.0;

pub struct Icon {
    normal: egui::TextureHandle,
    hover: egui::TextureHandle,
}

pub struct Icons {
    pub toc: Icon,
    pub bookmark: Icon,
    pub open: Icon,
    pub recent: Icon,
    /// Shown on the bookmark button after a press: done / not done.
    pub ok: Icon,
    pub err: Icon,
}

fn texture(ctx: &egui::Context, name: &str, png: &[u8]) -> egui::TextureHandle {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map(|i| {
            let i = i.into_rgba8();
            egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
        })
        .unwrap_or_else(|_| egui::ColorImage::filled([1, 1], egui::Color32::TRANSPARENT));
    ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
}

macro_rules! icon {
    ($ctx:expr, $name:literal) => {
        Icon {
            normal: texture($ctx, $name, include_bytes!(concat!("../assets/icons/", $name, ".png"))),
            hover: texture($ctx, concat!($name, "_hover"), include_bytes!(concat!("../assets/icons/", $name, "_hover.png"))),
        }
    };
}

impl Icons {
    pub fn load(ctx: &egui::Context) -> Icons {
        let err = texture(ctx, "err", include_bytes!("../assets/icons/err.png"));
        Icons {
            toc: icon!(ctx, "toc"),
            bookmark: icon!(ctx, "bookmark"),
            open: icon!(ctx, "open"),
            recent: icon!(ctx, "recent"),
            ok: icon!(ctx, "ok"),
            err: Icon { normal: err.clone(), hover: err },
        }
    }
}

/// An icon button. `on`: drawn as if hovered (panel open).
pub fn button(ui: &mut egui::Ui, icon: &Icon, tip: &str, on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(BOX, BOX), egui::Sense::click());
    let texture = if response.hovered() || on { &icon.hover } else { &icon.normal };
    let at = egui::Rect::from_center_size(rect.center(), egui::vec2(DRAWN, DRAWN));
    ui.painter().image(texture.id(), at, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    response.on_hover_text(tip)
}
