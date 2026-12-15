//! Right-click menu on selected text: `Copy`, `Define`, `LLM word` and `LLM prompt`. Not in the html, which
//! has the browser's own menu; it looks like the html's drop-down list (`::picker(select)`, lines 296-298), each row with its key.
//! egui ends a selection on any press, so `define.rs` takes the right press out of the input and asks for the selected text in the
//! same frame. This menu opens one frame later with that text.

use eframe::egui::{self, Color32, Stroke, StrokeKind};

use crate::keys;
use crate::theme::{Colors, ZOOM};
use crate::widgets;

/// Width of the rows.
const WIDTH: f32 = 170.0 * ZOOM;
/// Height of one row, about: only to keep the menu inside the window.
const ROW: f32 = 33.0 * ZOOM;
const PAD: f32 = 4.0 * ZOOM;
const TEXT: f32 = 14.0 * ZOOM;
const HINT: f32 = 12.0 * ZOOM;
const BORDER: f32 = 1.0;
const MARGIN: f32 = 8.0;

/// What the user picked.
pub enum Pick {
    Copy,
    Define,
    /// The row of the selected word for an LLM (`pronscan.rs` `word_copy`).
    Llm,
    /// The rules of the prompt alone (`pronscan.rs` `copy_prompt`).
    Prompt,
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
        let height = 4.0 * ROW + 2.0 * (PAD.round() + BORDER);
        let x = at.x.min(screen.right() - outer - MARGIN).max(screen.left() + MARGIN);
        let y = at.y.min(screen.bottom() - height - MARGIN).max(screen.top() + MARGIN);
        let frame = egui::Frame::new()
            .fill(colors.ui)
            .stroke(Stroke::new(BORDER, colors.border))
            .corner_radius(10.0 * ZOOM)
            .inner_margin(egui::Margin::same(PAD.round() as i8))
            .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(119) });
        let mut pick = None;
        let area = egui::Area::new(egui::Id::unique("copy menu")).order(egui::Order::Foreground).fixed_pos(egui::pos2(x, y)).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing.y = 0.0;
                let define = keys::text(keys::get(keys::Action::Define));
                let prompt = keys::text(keys::get(keys::Action::LlmPrompt));
                for (label, key, what) in [("Copy", "Ctrl + C", Pick::Copy), ("Define", define.as_str(), Pick::Define), ("LLM word", "", Pick::Llm), ("LLM prompt", prompt.as_str(), Pick::Prompt)] {
                    if row(ui, label, key, colors).clicked() {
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

/// One row (html `option`): no border, a soft fill under the pointer; the key that does the same, dim, on the right.
fn row(ui: &mut egui::Ui, label: &str, key: &str, colors: &Colors) -> egui::Response {
    let pad = egui::vec2(10.0 * ZOOM, 7.0 * ZOOM);
    let name = widgets::text(ui, label, widgets::font(TEXT), WIDTH - 2.0 * pad.x, 1);
    let hint = widgets::text(ui, key, widgets::font(HINT), WIDTH - 3.0 * pad.x - name.size().x, 1);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(WIDTH, name.size().y + 2.0 * pad.y), egui::Sense::click());
    let ink = if response.hovered() {
        ui.painter().rect(rect, 6.0 * ZOOM, colors.fg.gamma_multiply(0.14), Stroke::NONE, StrokeKind::Inside);
        colors.icon_hot
    } else {
        colors.icon
    };
    let at = egui::pos2(rect.left() + pad.x, rect.center().y - name.size().y / 2.0);
    ui.painter().galley(at, name, ink);
    let at = egui::pos2(rect.right() - pad.x - hint.size().x, rect.center().y - hint.size().y / 2.0);
    ui.painter().galley(at, hint, colors.icon.gamma_multiply(0.55));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
