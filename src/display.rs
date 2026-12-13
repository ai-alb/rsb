//! The display settings panel (html `#set`), top right under the bar. Not yet: interface size, font, themes, image backing.

use std::ops::RangeInclusive;

use eframe::egui::{self, Color32, Stroke};

use crate::theme::{self, Colors};
use crate::{look, widgets, START_SIZE};

/// Panel width (html 330), zoomed, and its padding.
const WIDTH: f32 = 330.0 * theme::ZOOM;
const PAD: f32 = 14.0;
/// Text size range of the slider (html 12 - 40). The page zoom can go beyond it.
const FONT: RangeInclusive<f32> = 12.0..=40.0;

/// What the panel changed this frame.
#[derive(Default)]
pub struct Changed {
    /// Size, width or spacing: the blocks are measured again.
    pub layout: bool,
    /// Brightness: the interface colours are set again.
    pub colors: bool,
}

#[derive(Default)]
pub struct Display {
    pub open: bool,
    /// Where the panel was last drawn.
    rect: Option<egui::Rect>,
}

impl Display {
    /// The pointer is on the panel: the wheel belongs to it, not to the book.
    pub fn hovered(&self, ctx: &egui::Context) -> bool {
        self.rect.is_some_and(|r| ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| r.contains(p))))
    }

    /// Shows the panel from `from` (lower edge of the bar) downwards. `size`: text size. `panel_width`: contents panel width.
    pub fn show(&mut self, ctx: &egui::Context, from: f32, size: &mut f32, panel_width: &mut Option<f32>, colors: &Colors) -> Changed {
        if !self.open {
            self.rect = None;
            return Changed::default();
        }
        let screen = ctx.content_rect();
        let width = WIDTH.min(screen.width() - 20.0).max(100.0);
        let at = egui::pos2(screen.right() - width - 10.0 * theme::ZOOM, from + 3.0);
        let frame = egui::Frame::new()
            .fill(colors.ui)
            .stroke(Stroke::new(1.0, colors.border))
            .corner_radius(10.0 * theme::ZOOM)
            .inner_margin(egui::Margin::same(PAD as i8))
            .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(110) });
        let room = (screen.bottom() - from - 30.0).max(80.0);
        let mut values = look::snapshot();
        let size_before = *size;
        let mut reset = false;
        let area = egui::Area::new(egui::Id::new("display panel")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(width - 2.0 * PAD - 2.0);
                ui.style_mut().override_font_id = Some(widgets::font(13.0 * theme::ZOOM));
                egui::ScrollArea::vertical().id_salt("display list").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0 * theme::ZOOM;
                    ui.spacing_mut().slider_width = (ui.available_width() - 90.0 * theme::ZOOM).max(60.0);
                    row(ui, "Font size", size, FONT, 1.0, " px");
                    row(ui, "Page width", &mut values[look::WIDTH], look::range(look::WIDTH), 10.0, " px");
                    row(ui, "Text brightness", &mut values[look::TEXT], look::range(look::TEXT), 5.0, " %");
                    row(ui, "Background brightness", &mut values[look::BACK], look::range(look::BACK), 5.0, " %");
                    row(ui, "Line spacing", &mut values[look::LINE], look::range(look::LINE), 0.05, "");
                    row(ui, "Paragraph spacing", &mut values[look::PARAGRAPH], look::range(look::PARAGRAPH), 0.1, " em");
                    ui.label(egui::RichText::new("Alignment").font(widgets::bold(13.0 * theme::ZOOM)));
                    let mut align = look::align();
                    let name = |a: look::Alignment| match a {
                        look::Alignment::Book => "Book default",
                        look::Alignment::Left => "Left",
                        look::Alignment::Justified => "Justified",
                    };
                    egui::ComboBox::from_id_salt("alignment").selected_text(name(align)).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
                        for a in [look::Alignment::Book, look::Alignment::Left, look::Alignment::Justified] {
                            ui.selectable_value(&mut align, a, name(a));
                        }
                    });
                    values[look::ALIGN] = align as u8 as f32;
                    let small = egui::vec2(10.0 * theme::ZOOM, 5.0 * theme::ZOOM);
                    if widgets::button(ui, "Reset display settings to defaults", widgets::font(13.0 * theme::ZOOM), small, 6.0 * theme::ZOOM, None, Color32::TRANSPARENT, colors.border, colors.fg).clicked() {
                        reset = true;
                    }
                });
            });
        });
        self.rect = Some(area.response.rect);
        let before = look::snapshot();
        if reset {
            look::reset();
            *size = START_SIZE;
            *panel_width = None;
        } else {
            look::set_all(&values);
        }
        let after = look::snapshot();
        let differs = |i: usize| (before[i] - after[i]).abs() > f32::EPSILON;
        Changed {
            layout: (*size - size_before).abs() > f32::EPSILON || differs(look::WIDTH) || differs(look::LINE) || differs(look::PARAGRAPH),
            colors: differs(look::TEXT) || differs(look::BACK),
        }
    }
}

/// A bold name over a slider with its number box.
fn row(ui: &mut egui::Ui, name: &str, value: &mut f32, range: RangeInclusive<f32>, step: f64, suffix: &str) {
    ui.label(egui::RichText::new(name).font(widgets::bold(13.0 * theme::ZOOM)));
    ui.add(egui::Slider::new(value, range).step_by(step).suffix(suffix).clamping(egui::SliderClamping::Edits));
}
