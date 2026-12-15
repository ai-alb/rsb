//! The pronunciation list panel on screen, and what its buttons start.

use eframe::egui::{self, Color32, Stroke, StrokeKind};

use crate::db::Db;
use crate::icons::Icons;
use crate::theme::{self, Colors, ZOOM};
use crate::{library, pron, pronfile, pronscan, pronuse, widgets};

use super::{faults, PronBox, Row};

/// Panel width (html 380) and padding (12), zoomed; the gap under the bar and to the window edges.
const WIDTH: f32 = 380.0 * ZOOM;
const PAD: f32 = 12.0 * ZOOM;
const TOP: f32 = 9.0 * ZOOM;
const EDGE: f32 = 10.0;
const GAP: f32 = 8.0 * ZOOM;
const RADIUS: f32 = 6.0 * ZOOM;
const TEXT: f32 = 14.0 * ZOOM;
const SMALL: f32 = 12.0 * ZOOM;
/// The close and play boxes (html `.bx`, 28 px).
const CLOSE: f32 = 28.0 * ZOOM;
/// A row this far above or below the list window is still drawn.
const CULL: f32 = 120.0 * ZOOM;

impl PronBox {
    /// Shows the panel from `from` (lower edge of the bar) downwards, at the right edge. `book`: the path of the open book.
    /// True when the stored list changed.
    pub fn show(&mut self, ctx: &egui::Context, from: f32, db: Option<&Db>, book: Option<&str>, icons: &Icons, colors: &Colors) -> Result<bool, String> {
        // Also while the panel is shut: the copy was asked for.
        self.scanned(ctx, db)?;
        if !self.open {
            self.rect = None;
            return Ok(false);
        }
        let mut saved = false;
        let want = match book {
            Some(book) if !self.all => pron::book_key(book),
            _ => pron::GLOBAL.to_owned(),
        };
        if self.key.as_deref() != Some(want.as_str()) {
            saved |= self.save(db)?;
            self.key = None;
            self.load(db, want)?;
        }
        if self.key.is_some() {
            if let Some(word) = self.pending.take() {
                self.place_word(word);
            }
        }
        self.uses.update(book);
        // An LLM answer: from `LLM paste` (any time within 5 s), or Ctrl+V with the pointer on the panel and no box having the keyboard.
        let pasted = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Paste(t) = e { Some(t.clone()) } else { None }));
        if let Some(text) = pasted {
            let asked = self.waiting.take().is_some_and(|t| t.elapsed().as_secs() < 5);
            if (asked || (self.hovered(ctx) && ctx.memory(|m| m.focused().is_none()))) && self.key.is_some() {
                self.paste(&text, db)?;
            }
        }
        if self.waiting.is_some_and(|t| t.elapsed().as_secs() >= 5) {
            self.waiting = None;
        }
        let screen = ctx.content_rect();
        let width = WIDTH.min(screen.width() - 2.0 * EDGE).max(200.0);
        let at = egui::pos2(screen.right() - EDGE - width, from + TOP);
        let pad = PAD.round();
        let frame = egui::Frame::new()
            .fill(colors.ui)
            .stroke(Stroke::new(1.0, colors.border))
            .corner_radius(10.0 * ZOOM)
            .inner_margin(egui::Margin::same(pad as i8))
            .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(119) });
        let room = (screen.bottom() - EDGE - at.y - 2.0 * (pad + 1.0)).max(160.0);
        let inner = width - 2.0 * (pad + 1.0);
        let faults = faults(&self.rows, self.known.as_ref());
        let count = self.rows.iter().filter(|r| !r.word.trim().is_empty() && !r.said.trim().is_empty()).count();
        let (mut close, mut add, mut remove, mut typing, mut tab) = (false, false, None, false, self.all);
        let can_undo = !self.undo.is_empty() || !self.replaced.is_empty();
        let undo_label = if self.imported { "Undo last import" } else { "Undo last paste" };
        let (mut ask, mut undo_click, note) = (false, false, self.note.clone());
        let (mut pick, mut export, mut keep, mut theirs, asking) = (false, false, false, false, !self.differ.is_empty());
        let (mut copy, mut prompt, scanning) = (false, false, self.scan.is_some());
        // The row whose word is being typed (not counted yet), and a clicked count.
        let (mut editing, mut go) = (None, None);
        // A pressed play button: its row and word.
        let mut say = None;
        // A pressed `LLM` button: its word.
        let mut one = None;
        let area = egui::Area::new(egui::Id::unique("pronunciation panel")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(inner);
                ui.set_max_height(room);
                ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
                // Title and the close box.
                let (head, _) = ui.allocate_exact_size(egui::vec2(inner, CLOSE), egui::Sense::hover());
                let title = widgets::text(ui, "Pronunciation", widgets::bold(13.0 * ZOOM), inner - CLOSE, 1);
                ui.painter().galley(egui::pos2(head.left(), head.center().y - title.size().y / 2.0), title, colors.fg.gamma_multiply(0.85));
                let cross = egui::Rect::from_min_size(egui::pos2(head.right() - CLOSE, head.top()), egui::Vec2::splat(CLOSE));
                if widgets::close(ui, cross, egui::Id::unique("pronunciation close"), icons, colors.border, colors).clicked() {
                    close = true;
                }
                // Which list.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0 * ZOOM;
                    let half = (inner - 4.0 * ZOOM) / 2.0;
                    for (name, all) in [("This book", false), ("All books", true)] {
                        let chosen = self.all == all;
                        let (fill, edge) = if chosen { (colors.bg, colors.mark) } else { (Color32::TRANSPARENT, colors.border) };
                        let pad = egui::vec2(8.0 * ZOOM, 4.0 * ZOOM);
                        if widgets::button(ui, name, widgets::font(SMALL), pad, RADIUS, Some(half), fill, edge, colors.fg).clicked() {
                            tab = all;
                        }
                    }
                });
                typing |= field(ui, egui::Id::unique("pronunciation filter"), &mut self.filter, "Filter\u{2026}", inner, colors.fg, colors).has_focus();
                let line = format!("{count} {}", if count == 1 { "rule" } else { "rules" });
                library::put(ui, &line, widgets::font(SMALL), inner, 1, colors.fg.gamma_multiply(0.7));
                // The rows. The height left for them: the rows above and the buttons, note and hint below take about 336, and 36
                // more while an import asks.
                let below = if asking { 372.0 } else { 336.0 };
                let list = (room - below * ZOOM).max(80.0);
                let filter = self.filter.trim().to_lowercase();
                egui::ScrollArea::vertical().id_salt("pronunciation list").max_height(list).auto_shrink([false, true]).show(ui, |ui| {
                    // Room for the scroll bar is kept, so that the close box is never under it.
                    let box_width = ((inner - 3.0 * CLOSE - 4.0 * GAP - crate::scroll::BAR_WIDTH - 4.0) / 2.0).max(60.0);
                    // Rows far from the window are not drawn, their space is kept (R46): a list of hundreds of rows is not laid out each frame.
                    let (view, spacing, focused) = (ui.clip_rect().expand(CULL), ui.spacing().item_spacing.y, ui.ctx().memory(|m| m.focused()));
                    for (i, row) in self.rows.iter_mut().enumerate() {
                        let new = self.focus.filter(|f| f.0 == row.id).map(|f| f.1);
                        let shown = filter.is_empty() || new.is_some() || row.word.to_lowercase().contains(&filter) || row.said.to_lowercase().contains(&filter);
                        if !shown {
                            continue;
                        }
                        let top = ui.cursor().top();
                        if let Some(&height) = self.heights.get(&row.id) {
                            // A row with the keyboard, or about to take it, is always drawn.
                            let busy = new.is_some() || focused.is_some_and(|f| f == egui::Id::unique(("pronunciation word", row.id)) || f == egui::Id::unique(("pronunciation said", row.id)));
                            if !busy && (top + height < view.top() || top > view.bottom()) {
                                ui.allocate_space(egui::vec2(ui.available_width(), (height - spacing).max(0.0)));
                                continue;
                            }
                        }
                        let fault = faults.get(i).and_then(Option::as_ref);
                        ui.horizontal(|ui| {
                            let (at, _) = ui.allocate_exact_size(egui::Vec2::splat(CLOSE), egui::Sense::hover());
                            let id = egui::Id::unique(("pronunciation play", row.id));
                            if pronuse::play(ui, at, id, self.playing == Some(row.id), !row.word.trim().is_empty(), icons, colors) {
                                say = Some((row.id, row.word.clone()));
                            }
                            let word = field(ui, egui::Id::unique(("pronunciation word", row.id)), &mut row.word, "word", box_width, colors.fg, colors);
                            // A respelling is grey (the voice guesses its sound), phonemes are not; a fault is red.
                            let ink = if fault.is_some() {
                                theme::RED
                            } else if row.said.trim_start().starts_with('/') {
                                colors.icon
                            } else {
                                colors.fg.gamma_multiply(0.75)
                            };
                            let said = field(ui, egui::Id::unique(("pronunciation said", row.id)), &mut row.said, "spoken as", box_width, ink, colors);
                            if let Some(on_said) = new {
                                let target = if on_said { &said } else { &word };
                                target.request_focus();
                                target.scroll_to_me(None);
                                // A panel that has just opened is only measured in this frame: asked again in the next.
                                if !ui.is_sizing_pass() {
                                    self.focus = None;
                                }
                            }
                            if word.has_focus() {
                                editing = Some(row.id);
                            }
                            typing |= word.has_focus() || said.has_focus() || new.is_some();
                            self.dirty |= word.changed() || said.changed();
                            if word.changed() || said.changed() {
                                self.news.remove(&row.id);
                            }
                            let (at, _) = ui.allocate_exact_size(egui::Vec2::splat(CLOSE), egui::Sense::hover());
                            if llm(ui, at, egui::Id::unique(("pronunciation llm", row.id)), !row.word.trim().is_empty(), colors) {
                                one = Some(row.word.clone());
                            }
                            let (cross, _) = ui.allocate_exact_size(egui::Vec2::splat(CLOSE), egui::Sense::hover());
                            if widgets::close(ui, cross, egui::Id::unique(("pronunciation remove", row.id)), icons, colors.border, colors).clicked() {
                                remove = Some(row.id);
                            }
                        });
                        if let Some(fault) = fault {
                            library::put(ui, fault, widgets::font(11.0 * ZOOM), inner, 2, theme::RED);
                        }
                        // Under the row: `new` for a row of an LLM answer (P5), and how often the book has the word.
                        let fresh = self.news.contains(&row.id);
                        let count = self.uses.get(&row.word);
                        if fresh || count.is_some() {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = GAP;
                                if fresh {
                                    pronuse::badge(ui);
                                }
                                if let Some((times, block)) = count {
                                    if pronuse::line(ui, times, inner, colors) {
                                        go = Some(block);
                                    }
                                }
                            });
                        }
                        // Its height with the space below it, as the cursor moved.
                        self.heights.insert(row.id, ui.cursor().top() - top);
                    }
                });
                let pad = egui::vec2(10.0 * ZOOM, 5.0 * ZOOM);
                if widgets::button(ui, "Add a word", widgets::font(TEXT), pad, RADIUS, Some(inner), colors.bg, colors.border, colors.fg).clicked() {
                    add = true;
                }
                // The rules of the prompt alone: copied once per LLM chat, the words (`P`, row `LLM`) follow.
                if widgets::button(ui, "Copy prompt", widgets::font(TEXT), pad, RADIUS, Some(inner), colors.bg, colors.border, colors.fg).clicked() {
                    prompt = true;
                }
                // The LLM buttons (layout A): copy the words to check, paste the answer, take the last one out.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    // The third button has the longest name.
                    let room = inner - 2.0 * GAP;
                    let (short, long) = (room * 0.3, room * 0.4);
                    let pad = egui::vec2(6.0 * ZOOM, 5.0 * ZOOM);
                    if scanning {
                        faded(ui, "Working\u{2026}", widgets::font(TEXT), pad, short, colors);
                    } else if widgets::button(ui, "LLM copy", widgets::font(TEXT), pad, RADIUS, Some(short), colors.bg, colors.border, colors.fg).clicked() {
                        copy = true;
                    }
                    if widgets::button(ui, "LLM paste", widgets::font(TEXT), pad, RADIUS, Some(short), colors.bg, colors.border, colors.fg).clicked() {
                        ask = true;
                    }
                    if can_undo {
                        if widgets::button(ui, undo_label, widgets::font(TEXT), pad, RADIUS, Some(long), colors.bg, colors.border, colors.fg).clicked() {
                            undo_click = true;
                        }
                    } else {
                        faded(ui, undo_label, widgets::font(TEXT), pad, long, colors);
                    }
                });
                // The file buttons, on a row of their own.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    let half = (inner - GAP) / 2.0;
                    let pad = egui::vec2(6.0 * ZOOM, 5.0 * ZOOM);
                    if widgets::button(ui, "Import\u{2026}", widgets::font(TEXT), pad, RADIUS, Some(half), colors.bg, colors.border, colors.fg).clicked() {
                        pick = true;
                    }
                    if widgets::button(ui, "Export\u{2026}", widgets::font(TEXT), pad, RADIUS, Some(half), colors.bg, colors.border, colors.fg).clicked() {
                        export = true;
                    }
                });
                if !note.is_empty() {
                    library::put(ui, &note, widgets::font(11.0 * ZOOM), inner, 3, colors.fg.gamma_multiply(0.85));
                }
                if asking {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        let half = (inner - GAP) / 2.0;
                        let pad = egui::vec2(6.0 * ZOOM, 5.0 * ZOOM);
                        if widgets::button(ui, "Keep mine", widgets::font(TEXT), pad, RADIUS, Some(half), colors.bg, colors.border, colors.fg).clicked() {
                            keep = true;
                        }
                        if widgets::button(ui, "Use file", widgets::font(TEXT), pad, RADIUS, Some(half), colors.bg, colors.border, colors.fg).clicked() {
                            theirs = true;
                        }
                    });
                }
                let hint = "A word or several, then how to say it: spelled as it sounds, or phonemes as /\u{2026}/.";
                library::put(ui, hint, widgets::font(11.0 * ZOOM), inner, 3, colors.fg.gamma_multiply(0.7));
            });
        });
        self.rect = Some(area.response.rect);
        if go.is_some() {
            ctx.request_repaint();
        }
        let done = self.rows.iter().filter(|r| Some(r.id) != editing).map(|r| r.word.as_str());
        self.uses.after(book, done, go);
        if let Some((id, word)) = say {
            self.news.remove(&id);
            if self.playing == Some(id) {
                self.playing = None;
                self.play = Some(None);
            } else {
                self.playing = Some(id);
                let block = self.uses.get(&word).filter(|u| u.0 > 0).map(|u| u.1);
                self.play = Some(Some((word, block)));
            }
            ctx.request_repaint();
        }
        if let Some(word) = one {
            self.asked = Some(pronscan::name(&word));
            self.note = format!("LLM paste puts the answer in the row of {}.", word.trim());
            self.row_copy = Some(word);
            ctx.request_repaint();
        }
        if copy {
            self.copy_asked = true;
            ctx.request_repaint();
        }
        if prompt {
            self.prompt_asked = true;
            ctx.request_repaint();
        }
        if ask {
            self.waiting = Some(std::time::Instant::now());
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        if undo_click && can_undo {
            self.undo_last();
            ctx.request_repaint();
        }
        if keep {
            self.differ.clear();
            self.note = "Kept yours.".to_owned();
            ctx.request_repaint();
        }
        if theirs {
            self.use_file();
            ctx.request_repaint();
        }
        if pick && self.key.is_some() {
            match pronfile::pick() {
                None => {}
                Some(Ok(text)) => self.import(&text),
                Some(Err(e)) => self.note = e,
            }
            ctx.request_repaint();
        }
        if export && self.key.is_some() {
            self.export(book.filter(|_| !self.all));
            ctx.request_repaint();
        }
        if let Some(id) = remove {
            if self.playing == Some(id) {
                self.playing = None;
                self.play = Some(None);
                ctx.request_repaint();
            }
            self.rows.retain(|r| r.id != id);
            self.news.remove(&id);
            self.dirty = true;
        }
        if add && self.key.is_some() {
            self.next += 1;
            self.rows.push(Row { id: self.next, ..Row::default() });
            self.focus = Some((self.next, false));
            self.filter.clear();
            typing = true;
            ctx.request_repaint();
        }
        // Written once no box has the keyboard, and at once when the list or the panel is left.
        // A list that cannot be written still lets the tab and the close box work (R44): the error is given after.
        let mut failed = None;
        if !typing || close || tab != self.all {
            match self.save(db) {
                Ok(done) => saved |= done,
                Err(e) => failed = Some(e),
            }
        }
        if tab != self.all {
            self.all = tab;
            ctx.request_repaint();
        }
        if close {
            self.open = false;
        }
        failed.map_or(Ok(saved), Err)
    }
}

/// The `LLM` box of a row, as the play box: a prompt for this word only. Dim and dead without a word. True when clicked.
fn llm(ui: &egui::Ui, rect: egui::Rect, id: egui::Id, ready: bool, colors: &Colors) -> bool {
    let sense = if ready { egui::Sense::click() } else { egui::Sense::hover() };
    let response = ui.interact(rect, id, sense);
    let (edge, ink) = if !ready {
        (colors.border, colors.fg.gamma_multiply(0.35))
    } else if response.hovered() {
        (theme::ACCENT, theme::ACCENT)
    } else {
        (colors.border, colors.fg)
    };
    ui.painter().rect(rect, RADIUS, Color32::TRANSPARENT, Stroke::new(1.0, edge), StrokeKind::Inside);
    let galley = widgets::text(ui, "LLM", widgets::font(10.0 * ZOOM), rect.width(), 1);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    response.clicked()
}

/// A button that cannot be pressed now: as `widgets::button`, dim, and no colour change under the pointer.
fn faded(ui: &mut egui::Ui, label: &str, font: egui::FontId, pad: egui::Vec2, width: f32, colors: &Colors) {
    let galley = widgets::text(ui, label, font, width - 2.0 * pad.x, 1);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, galley.size().y + 2.0 * pad.y), egui::Sense::hover());
    ui.painter().rect(rect, RADIUS, colors.bg, Stroke::new(1.0, colors.border), StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, colors.fg.gamma_multiply(0.35));
}

/// A text box as the search box (html `#sq`): book background, 1 px border, accent under the pointer and while typed in.
fn field(ui: &mut egui::Ui, id: egui::Id, text: &mut String, hint: &str, width: f32, ink: Color32, colors: &Colors) -> egui::Response {
    let frame = egui::Frame::new().fill(colors.bg).stroke(Stroke::new(1.0, colors.border)).corner_radius(RADIUS).inner_margin(egui::Margin::symmetric(8, 5));
    let boxed = frame.show(ui, |ui| {
        egui::TextEdit::singleline(text)
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(widgets::font(TEXT))
            .text_color(ink)
            .hint_text(hint)
            .desired_width((width - 18.0).max(10.0))
            .show(ui)
    });
    let edit = boxed.inner.response.response;
    if boxed.response.hovered() || edit.has_focus() {
        ui.painter().rect_stroke(boxed.response.rect, RADIUS, Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
    }
    edit
}
