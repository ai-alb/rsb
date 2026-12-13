//! Right-click menu on selected text: `Copy` and `Define` (user 2026-12-13: "copy right click still not done"). Not in the html, which
//! has the browser's own menu. egui ends a selection on any press, so `define.rs` takes the right press out of the input and asks for
//! the selected text in the same frame. This menu opens one frame later with that text.

use eframe::egui::{self, Color32, Stroke};

use crate::theme::{Colors, ZOOM};
use crate::widgets;

/// Width of the buttons.
const WIDTH: f32 = 150.0 * ZOOM;
/// Height of one button, about: only to keep the menu inside the window.
const ROW: f32 = 34.0 * ZOOM;
const PAD: f32 = 6.0 * ZOOM;
const GAP: f32 = 4.0 * ZOOM;
const TEXT: f32 = 14.0 * ZOOM;
const RADIUS: f32 = 6.0 * ZOOM;
const BORDER: f32 = 2.0;
const MARGIN: f32 = 8.0;

/// What the user picked.
pub enum Pick {
    Copy,
    Define,
}

#[derive(Default)]
pub struct Menu {
    /// Where the pointer was, and the selected text.
    open: Option<(egui::Pos2, String)>,
}

impl Menu {
    /// Opens the menu at `at` (a menu that is open moves there).
    pub fn open(&mut self, at: egui::Pos2, text: String) {
        self.open = Some((at, text));
    }

    /// Draws the menu. A pick closes it and comes back with the text. A press outside it, or `Esc`, closes it too.
    pub fn show(&mut self, ctx: &egui::Context, colors: &Colors) -> Option<(Pick, String)> {
        let (at, text) = self.open.clone()?;
        let screen = ctx.content_rect();
        let outer = WIDTH + 2.0 * (PAD.round() + BORDER);
        let height = 2.0 * ROW + GAP + 2.0 * (PAD.round() + BORDER);
        let x = at.x.min(screen.right() - outer - MARGIN).max(screen.left() + MARGIN);
        let y = at.y.min(screen.bottom() - height - MARGIN).max(screen.top() + MARGIN);
        let frame = egui::Frame::new()
            .fill(colors.ui)
            .stroke(Stroke::new(BORDER, colors.border))
            .corner_radius(10.0 * ZOOM)
            .inner_margin(egui::Margin::same(PAD.round() as i8))
            .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(110) });
        let mut pick = None;
        let area = egui::Area::new(egui::Id::unique("copy menu")).order(egui::Order::Foreground).fixed_pos(egui::pos2(x, y)).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing.y = GAP;
                for (label, what) in [("Copy", Pick::Copy), ("Define", Pick::Define)] {
                    let pad = egui::vec2(10.0 * ZOOM, 6.0 * ZOOM);
                    if widgets::button(ui, label, widgets::font(TEXT), pad, RADIUS, Some(WIDTH), colors.bg, colors.border, colors.fg).clicked() {
                        pick = Some(what);
                    }
                }
            });
        });
        if let Some(pick) = pick {
            self.open = None;
            return Some((pick, text));
        }
        let rect = area.response.rect;
        let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p)));
        if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = None;
        }
        None
    }
}
