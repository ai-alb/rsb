//! The display settings panel (html `#set`), top right under the bar. Not yet: interface size, font, themes, image backing.

use std::ops::RangeInclusive;

use eframe::egui::{self, Color32, Stroke};

use crate::theme::{self, Colors};
use crate::{fonts, look, widgets, START_SIZE};

/// Panel width (html 330), zoomed, and its padding (html 14), border (html `border-width` 2) and zoomed text size (html 14).
const WIDTH: f32 = 330.0 * theme::ZOOM;
const PAD: f32 = 14.0 * theme::ZOOM;
const BORDER: f32 = 2.0;
const TEXT: f32 = 14.0 * theme::ZOOM;
/// Gap under the bar (html `--bh`: bar height + 9 px) and to the window bottom (html `max-height`: 10 px).
const TOP: f32 = 9.0 * theme::ZOOM;
const BOTTOM: f32 = 10.0;
/// Padding above and below every row (html 7h: `padding: 10px 0`) and between a name and its control (html grid gap 6).
const ROW: f32 = 10.0 * theme::ZOOM;
const NAME_GAP: f32 = 6.0 * theme::ZOOM;
/// Corner radius of boxes and buttons (html 6).
const RADIUS: f32 = 6.0 * theme::ZOOM;
/// Text size range of the slider (html 12 - 40). The page zoom can go beyond it.
const FONT: RangeInclusive<f32> = 12.0..=40.0;

/// What the panel changed this frame.
#[derive(Default)]
pub struct Changed {
    /// Size, width or spacing: the blocks are measured again.
    pub layout: bool,
    /// Brightness: the interface colours are set again.
    pub colors: bool,
    /// The book font: new fonts are loaded.
    pub font: bool,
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

    /// The point is on the panel as last drawn.
    pub fn contains(&self, at: egui::Pos2) -> bool {
        self.rect.is_some_and(|r| r.contains(at))
    }

    /// Shows the panel from `from` (lower edge of the bar) downwards. `size`: text size. `panel_width`: contents panel width.
    pub fn show(&mut self, ctx: &egui::Context, from: f32, size: &mut f32, panel_width: &mut Option<f32>, colors: &Colors) -> Changed {
        if !self.open {
            self.rect = None;
            return Changed::default();
        }
        let screen = ctx.content_rect();
        let width = WIDTH.min(screen.width() - 20.0).max(100.0);
        let at = egui::pos2(screen.right() - width - 10.0 * theme::ZOOM, from + TOP);
        let pad = PAD.round();
        let frame = egui::Frame::new()
            .fill(colors.ui)
            .stroke(Stroke::new(BORDER, colors.border))
            .corner_radius(10.0 * theme::ZOOM)
            .inner_margin(egui::Margin::same(pad as i8))
            .shadow(egui::Shadow { offset: [0, 10], blur: 29, spread: 0, color: Color32::from_black_alpha(119) });
        // The panel is as tall as its rows, but its lower edge stays 10 px above the window's (html `#set` `max-height`).
        let room = (screen.bottom() - BOTTOM - at.y - 2.0 * (pad + BORDER)).max(80.0);
        let mut values = look::snapshot();
        let size_before = *size;
        let mut reset = false;
        let area = egui::Area::new(egui::Id::unique("display panel")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(width - 2.0 * (pad + BORDER));
                ui.style_mut().override_font_id = Some(widgets::font(TEXT));
                ui.spacing_mut().button_padding = egui::vec2(8.0 * theme::ZOOM, 5.0 * theme::ZOOM);
                // Boxes and buttons take the book background, sliders the accent colour (html `--bg`, `accent-color`).
                let radius: egui::CornerRadius = RADIUS.into();
                let visuals = ui.visuals_mut();
                visuals.selection.bg_fill = theme::ACCENT;
                for state in [&mut visuals.widgets.inactive, &mut visuals.widgets.hovered, &mut visuals.widgets.active, &mut visuals.widgets.open] {
                    state.weak_bg_fill = colors.bg;
                    state.corner_radius = radius;
                }
                egui::ScrollArea::vertical().id_salt("display list").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0 * theme::ZOOM, 0.0);
                    ui.spacing_mut().slider_width = (ui.available_width() - 90.0 * theme::ZOOM).max(60.0);
                    row(ui, "Font size", size, FONT, 1.0, " px");
                    split(ui, colors, true);
                    row(ui, "Page width", &mut values[look::WIDTH], look::range(look::WIDTH), 10.0, " px");
                    split(ui, colors, true);
                    row(ui, "Text brightness", &mut values[look::TEXT], look::range(look::TEXT), 5.0, " %");
                    split(ui, colors, true);
                    row(ui, "Background brightness", &mut values[look::BACK], look::range(look::BACK), 5.0, " %");
                    split(ui, colors, true);
                    row(ui, "Line spacing", &mut values[look::LINE], look::range(look::LINE), 0.05, "");
                    split(ui, colors, true);
                    row(ui, "Paragraph spacing", &mut values[look::PARAGRAPH], look::range(look::PARAGRAPH), 0.1, " em");
                    split(ui, colors, true);
                    ui.label(egui::RichText::new("Font").font(widgets::bold(TEXT)));
                    ui.add_space(NAME_GAP);
                    let mut font = look::font();
                    egui::ComboBox::from_id_salt("font").selected_text(fonts::NAMES[font]).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
                        for (i, name) in fonts::NAMES.iter().enumerate() {
                            ui.selectable_value(&mut font, i, *name);
                        }
                    });
                    values[look::FONT] = font as f32;
                    split(ui, colors, true);
                    ui.label(egui::RichText::new("Alignment").font(widgets::bold(TEXT)));
                    ui.add_space(NAME_GAP);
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
                    // html `#set>*` gives the reset button `padding: 10px 0` and no gap above it: the button sits on the line.
                    split(ui, colors, false);
                    let full = ui.available_width();
                    if widgets::button(ui, "Reset display settings to defaults", widgets::font(TEXT), egui::vec2(0.0, ROW), RADIUS, Some(full), colors.bg, colors.border, colors.fg).clicked() {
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
            font: differs(look::FONT),
        }
    }
}

/// A bold name over a slider with its number box.
fn row(ui: &mut egui::Ui, name: &str, value: &mut f32, range: RangeInclusive<f32>, step: f64, suffix: &str) {
    ui.label(egui::RichText::new(name).font(widgets::bold(TEXT)));
    ui.add_space(NAME_GAP);
    ui.add(egui::Slider::new(value, range).step_by(step).suffix(suffix).clamping(egui::SliderClamping::Edits));
}

/// The end of a row (html 7h): padding below it and a 1 px `--sep` line. `pad_below`: padding above the next row too.
fn split(ui: &mut egui::Ui, colors: &Colors, pad_below: bool) {
    ui.add_space(ROW);
    let left = ui.cursor().left();
    ui.painter().hline(egui::Rangef::new(left, left + ui.available_width()), ui.cursor().top() + 0.5, Stroke::new(1.0, colors.sep));
    ui.add_space(1.0 + if pad_below { ROW } else { 0.0 });
}
