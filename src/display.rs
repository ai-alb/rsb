//! The display settings panel (html `#set`), top right under the bar. Not yet: interface size, font, themes, image backing.

use std::ops::RangeInclusive;

use eframe::egui::{self, Color32, Stroke};

use crate::theme::{self, Colors};
use crate::{fonts, look, widgets, START_SIZE};

/// Panel width (html 330), zoomed, and its padding (html 14), border (html `border-width` 2) and zoomed text size (html 14).
const WIDTH: f32 = 330.0 * theme::ZOOM;
const PAD: f32 = 14.0 * theme::ZOOM;
pub(crate) const BORDER: f32 = 2.0;
pub(crate) const TEXT: f32 = 14.0 * theme::ZOOM;
/// Gap under the bar (html `--bh`: bar height + 9 px) and to the window bottom (html `max-height`: 10 px).
const TOP: f32 = 9.0 * theme::ZOOM;
const BOTTOM: f32 = 10.0;
/// Padding above and below every row (html 7h: `padding: 10px 0`) and between a name and its control (html grid gap 6).
pub(crate) const ROW: f32 = 10.0 * theme::ZOOM;
pub(crate) const NAME_GAP: f32 = 6.0 * theme::ZOOM;
/// Corner radius of boxes and buttons (html 6).
pub(crate) const RADIUS: f32 = 6.0 * theme::ZOOM;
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
                // An `Area` starts 600 x 400 and later keeps its last size: the scroll area must be told the room (egui `ScrollArea` height = min(available, `max_height`)).
                ui.set_max_height(room);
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
                    hint(ui, colors);
                    split(ui, colors, true);
                    row(ui, colors, "Font size", size, FONT, 1.0, " px");
                    split(ui, colors, true);
                    row(ui, colors, "Page width", &mut values[look::WIDTH], look::range(look::WIDTH), 10.0, " px");
                    split(ui, colors, true);
                    row(ui, colors, "Text brightness", &mut values[look::TEXT], look::range(look::TEXT), 5.0, " %");
                    split(ui, colors, true);
                    row(ui, colors, "Background brightness", &mut values[look::BACK], look::range(look::BACK), 5.0, " %");
                    split(ui, colors, true);
                    row(ui, colors, "Line spacing", &mut values[look::LINE], look::range(look::LINE), 0.05, "");
                    split(ui, colors, true);
                    row(ui, colors, "Paragraph spacing", &mut values[look::PARAGRAPH], look::range(look::PARAGRAPH), 0.1, " em");
                    split(ui, colors, true);
                    let mut white = look::white_images();
                    ui.checkbox(&mut white, "White behind transparent images");
                    values[look::IMAGE] = if white { 1.0 } else { 0.0 };
                    split(ui, colors, true);
                    ui.label(egui::RichText::new("Font").font(widgets::bold(TEXT)));
                    ui.add_space(NAME_GAP);
                    let mut font = look::font();
                    let list = egui::ComboBox::from_id_salt("font").selected_text(fonts::NAMES[font]).width(ui.available_width() - 8.0).popup_style(egui::style::StyleModifier::new(list_style(colors))).show_ui(ui, |ui| {
                        for (i, name) in fonts::NAMES.iter().enumerate() {
                            ui.selectable_value(&mut font, i, *name);
                        }
                    });
                    // Alt + wheel up: the item above (html `select` branch of the wheel handler).
                    let n = alt_wheel_list(ui, list.response.rect);
                    font = (font as i32 - n).clamp(0, fonts::NAMES.len() as i32 - 1) as usize;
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
                    let all = [look::Alignment::Book, look::Alignment::Left, look::Alignment::Justified];
                    let list = egui::ComboBox::from_id_salt("alignment").selected_text(name(align)).width(ui.available_width() - 8.0).popup_style(egui::style::StyleModifier::new(list_style(colors))).show_ui(ui, |ui| {
                        for a in all {
                            ui.selectable_value(&mut align, a, name(a));
                        }
                    });
                    let n = alt_wheel_list(ui, list.response.rect);
                    if n != 0 {
                        let at = all.iter().position(|a| *a == align).unwrap_or(0) as i32;
                        align = all[(at - n).clamp(0, 2) as usize];
                    }
                    values[look::ALIGN] = align as u8 as f32;
                    // html `#set>*` gives the reset button `padding: 10px 0` and no gap above it: the button sits on the line.
                    split(ui, colors, false);
                    let full = ui.available_width();
                    if widgets::danger(ui, "Reset display settings to defaults", widgets::font(TEXT), egui::vec2(0.0, ROW), RADIUS, Some(full), colors.bg, colors.border, colors.fg).clicked() {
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

/// The font and alignment lists as the html picker draws them (CSS 295-300): rounded panel, 4 px padding, rows 7 x 10 px with a 6 px
/// radius, a light tint under the pointer, the accent tint (24 %) on the chosen row. The popup has its own style, so it is set here.
pub(crate) fn list_style(colors: &Colors) -> impl Fn(&mut egui::Style) + Send + Sync + 'static {
    let (fill, border, fg) = (colors.ui, colors.border, colors.fg);
    move |style: &mut egui::Style| {
        style.override_font_id = Some(widgets::font(TEXT));
        style.spacing.menu_margin = egui::Margin::same((4.0 * theme::ZOOM).round() as i8);
        style.spacing.item_spacing = egui::Vec2::ZERO;
        style.spacing.button_padding = egui::vec2(10.0 * theme::ZOOM, 7.0 * theme::ZOOM);
        let radius: egui::CornerRadius = RADIUS.into();
        let visuals = &mut style.visuals;
        visuals.menu_corner_radius = (10.0 * theme::ZOOM).into();
        visuals.window_fill = fill;
        visuals.window_stroke = Stroke::new(1.0, border);
        visuals.selection.bg_fill = theme::ACCENT.gamma_multiply(0.24);
        visuals.selection.stroke = Stroke::new(1.0, fg);
        for (state, tint) in [
            (&mut visuals.widgets.inactive, Color32::TRANSPARENT),
            (&mut visuals.widgets.hovered, fg.gamma_multiply(0.14)),
            (&mut visuals.widgets.active, fg.gamma_multiply(0.14)),
        ] {
            state.weak_bg_fill = tint;
            state.bg_fill = tint;
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke = Stroke::new(1.0, fg);
            state.corner_radius = radius;
            state.expansion = 0.0;
        }
    }
}

/// Slider thumb (html range input 16 px) and rail (4 px), zoomed. Colour of the rail beyond the thumb.
const THUMB: f32 = 16.0 * theme::ZOOM;
const RAIL: f32 = 4.0 * theme::ZOOM;
const TRACK: Color32 = Color32::from_rgb(0x42, 0x48, 0x4a);
/// Number box width (html `input[type=number]` 72 px) and gap to the slider (html grid gap 8), zoomed.
const BOX: f32 = 72.0 * theme::ZOOM;
const GAP: f32 = 8.0 * theme::ZOOM;

/// A bold name over a slider with its number box and unit (html `#set label`).
pub(crate) fn row(ui: &mut egui::Ui, colors: &Colors, name: &str, value: &mut f32, range: RangeInclusive<f32>, step: f64, suffix: &str) {
    ui.label(egui::RichText::new(name).font(widgets::bold(TEXT)));
    ui.add_space(NAME_GAP);
    // The unit sits beside the box and takes its width from the slider (html grid column `auto`).
    let unit = if suffix.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(suffix.to_owned(), widgets::font(TEXT), colors.fg).size().x };
    let track = (ui.available_width() - GAP - BOX - unit).max(60.0);
    let line = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        slider(ui, track, value, &range, step);
        ui.add_space(GAP);
        number_box(ui, name, value, &range, step, colors);
        if !suffix.is_empty() {
            ui.label(egui::RichText::new(suffix).font(widgets::font(TEXT)));
        }
    });
    // Alt + wheel over the controls: one step per notch, up = more (html wheel handler on `#set`).
    let notches = alt_wheel(ui, line.response.rect);
    if notches != 0 {
        let (low, high, step) = (*range.start(), *range.end(), step as f32);
        *value = (((*value + notches as f32 * step) / step).round() * step).clamp(low, high);
    }
}

/// Wheel notches with Alt held while the pointer is over `rect`: up counts +1, down -1. They are taken from the input, so
/// the panel does not scroll with them.
fn alt_wheel(ui: &egui::Ui, rect: egui::Rect) -> i32 {
    if !ui.rect_contains_pointer(rect) {
        return 0;
    }
    ui.input_mut(|i| {
        let mut notches = 0;
        for event in &i.events {
            if let egui::Event::MouseWheel { delta, modifiers, .. } = event {
                if modifiers.alt && delta.y != 0.0 {
                    notches += if delta.y > 0.0 { 1 } else { -1 };
                }
            }
        }
        if notches != 0 {
            i.smooth_scroll_delta = egui::Vec2::ZERO;
        }
        notches
    })
}

/// A list takes one step per 120 ms at most (html `now - wt > 120`): -1, 0 or 1.
pub(crate) fn alt_wheel_list(ui: &egui::Ui, rect: egui::Rect) -> i32 {
    let notches = alt_wheel(ui, rect);
    if notches == 0 {
        return 0;
    }
    let now = ui.input(|i| i.time);
    let id = egui::Id::unique("display list wheel");
    let last = ui.ctx().data(|d| d.get_temp::<f64>(id)).unwrap_or(f64::NEG_INFINITY);
    if now - last < 0.12 {
        return 0;
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, now));
    notches.signum()
}

/// The first line of the panel (html `#wh`): 12 px, 70 % opacity.
fn hint(ui: &mut egui::Ui, colors: &Colors) {
    let size = 12.0 * theme::ZOOM;
    let ink = colors.fg.gamma_multiply(0.7);
    let format = |font: egui::FontId| egui::TextFormat { font_id: font, color: ink, line_height: Some(size * 1.4), ..Default::default() };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    job.append("Alt + scroll", 0.0, format(widgets::bold(size)));
    job.append(" over a slider, number box or list changes it.", 0.0, format(widgets::font(size)));
    ui.label(job);
}

/// The value as the html number box shows it: whole numbers for whole steps, else up to two decimals.
fn shown(value: f32, step: f64) -> String {
    if step >= 1.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.2}").trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// A range slider drawn like the html one: grey rail, accent fill up to the thumb, accent round thumb.
pub fn slider(ui: &mut egui::Ui, width: f32, value: &mut f32, range: &RangeInclusive<f32>, step: f64) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, THUMB), egui::Sense::click_and_drag());
    let (low, high) = (*range.start(), *range.end());
    let half = THUMB / 2.0;
    let run = (rect.width() - THUMB).max(1.0);
    if response.is_pointer_button_down_on() || response.dragged() {
        if let Some(at) = response.interact_pointer_pos() {
            let part = ((at.x - rect.left() - half) / run).clamp(0.0, 1.0);
            let step = step as f32;
            *value = (low + (part * (high - low) / step).round() * step).clamp(low, high);
        }
    }
    let part = ((*value - low) / (high - low)).clamp(0.0, 1.0);
    let x = rect.left() + half + part * run;
    let rail = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width(), RAIL));
    let painter = ui.painter();
    painter.rect_filled(rail, RAIL / 2.0, TRACK);
    painter.rect_filled(egui::Rect::from_min_max(rail.min, egui::pos2(x, rail.max.y)), RAIL / 2.0, theme::ACCENT);
    let ink = if response.hovered() || response.dragged() { theme::ACCENT.lerp_to_gamma(Color32::WHITE, 0.2) } else { theme::ACCENT };
    painter.circle_filled(egui::pos2(x, rect.center().y), half, ink);
}

/// A number box drawn like the html one: book background, 1 px border, accent border on hover. Typing sets the value.
fn number_box(ui: &mut egui::Ui, name: &str, value: &mut f32, range: &RangeInclusive<f32>, step: f64, colors: &Colors) {
    let id = ui.scope_id().with(("number box", name));
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let mut text = if focused { ui.ctx().data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| shown(*value, step)) } else { shown(*value, step) };
    let pad_x = (6.0 * theme::ZOOM).round();
    let frame = egui::Frame::new()
        .fill(colors.bg)
        .stroke(Stroke::new(1.0, colors.border))
        .corner_radius(RADIUS)
        .inner_margin(egui::Margin::symmetric(pad_x as i8, (3.0 * theme::ZOOM).round() as i8));
    let boxed = frame.show(ui, |ui| {
        egui::TextEdit::singleline(&mut text)
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(widgets::font(TEXT))
            .desired_width((BOX - 2.0 * pad_x - 2.0).max(10.0))
            .show(ui)
    });
    let edit = boxed.inner.response;
    if edit.changed() {
        ui.ctx().data_mut(|d| d.insert_temp(id, text.clone()));
        if let Some(typed) = text.trim().replace(',', ".").parse::<f32>().ok().filter(|v| v.is_finite()) {
            *value = typed.clamp(*range.start(), *range.end());
        }
    } else if !edit.has_focus() {
        ui.ctx().data_mut(|d| d.remove_temp::<String>(id));
    }
    if boxed.response.hovered() || edit.has_focus() {
        ui.painter().rect_stroke(boxed.response.rect, RADIUS, Stroke::new(1.0, theme::ACCENT), egui::StrokeKind::Inside);
    }
}

/// The end of a row (html 7h): padding below it and a 1 px `--sep` line. `pad_below`: padding above the next row too.
pub(crate) fn split(ui: &mut egui::Ui, colors: &Colors, pad_below: bool) {
    ui.add_space(ROW);
    let left = ui.cursor().left();
    ui.painter().hline(egui::Rangef::new(left, left + ui.available_width()), ui.cursor().top() + 0.5, Stroke::new(1.0, colors.sep));
    ui.add_space(1.0 + if pad_below { ROW } else { 0.0 });
}
