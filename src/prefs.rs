//! The settings window (user 2026-12-13): the shortcut editor and the library settings. The gear button in the book bar,
//! the gear in the library and the Settings key open it, under the gear. The look is Claude's pick (not in the html).

use eframe::egui::{self, Color32, Stroke};

use crate::icons::Icons;
use crate::keys::{self, Action};
use crate::theme::{self, Colors, ZOOM};
use crate::voice::Voice;
use crate::{library, recents, scroll, widgets};

const WIDTH: f32 = 460.0;
const PAD: f32 = 14.0;
/// Least space between the window and the edge of the app window.
const MARGIN: f32 = 8.0;
const CLOSE: f32 = 28.0 * ZOOM;
/// Key button width in the editor.
const KEY_BUTTON: f32 = 150.0 * ZOOM;
/// The key reset waits for a second press (`library::settings_rows` uses 1 and 2).
const KEYS_MARK: u8 = 3;

/// What the window asks the app to do.
pub enum Request {
    /// A key binding changed: write them to the database.
    Keys,
    Library(recents::Action),
    /// Ask for the voice folder.
    VoiceFolder,
    /// Back to the default voice folder.
    DefaultVoiceFolder,
}

#[derive(Default)]
pub struct Prefs {
    pub open: bool,
    /// The action whose key is being chosen: the next key press becomes its binding.
    capture: Option<Action>,
    /// Why the last key was refused.
    refused: Option<String>,
    /// The button that waits for a second press.
    armed: u8,
    /// Where the window was last drawn.
    rect: Option<egui::Rect>,
}

impl Prefs {
    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open = true;
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.capture = None;
        self.refused = None;
        self.armed = 0;
    }

    /// A key is being chosen: no shortcut may act on it.
    pub fn capturing(&self) -> bool {
        self.open && self.capture.is_some()
    }

    /// Esc: ends the choice of a key, else closes the window. False when the window is shut.
    pub fn escape(&mut self) -> bool {
        if !self.open {
            return false;
        }
        if self.capture.take().is_some() {
            self.refused = None;
        } else {
            self.close();
        }
        true
    }

    /// `p` is inside the window (before its first frame, anywhere).
    pub fn contains(&self, p: egui::Pos2) -> bool {
        self.rect.is_none_or(|r| r.contains(p))
    }

    pub fn hovered(&self, ctx: &egui::Context) -> bool {
        self.open && self.rect.is_some_and(|r| ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| r.contains(p))))
    }

    /// `corner`: where the window's top right corner goes, just under the gear.
    pub fn show(&mut self, ctx: &egui::Context, corner: egui::Pos2, icons: &Icons, colors: &Colors, voice: &Voice) -> Option<Request> {
        if !self.open {
            self.rect = None;
            return None;
        }
        let mut request = None;
        // The key being chosen: the first key press of this frame (Esc is `escape`).
        if let Some(action) = self.capture {
            let got = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } if *key != egui::Key::Escape => Some(keys::from_press(*key, *modifiers)),
                    _ => None,
                })
            });
            if let Some(binding) = got {
                if let Some(other) = keys::conflict(binding, action) {
                    self.refused = Some(format!("{} is used for {}.", keys::text(binding), other.label()));
                } else {
                    keys::set(action, binding);
                    self.capture = None;
                    self.refused = None;
                    request = Some(Request::Keys);
                }
            }
        }
        let screen = ctx.content_rect();
        let width = WIDTH.min(screen.width() - 2.0 * MARGIN).max(240.0);
        let room = (screen.bottom() - corner.y - MARGIN).max(160.0);
        let inner = width - 2.0 * (PAD + 1.0);
        let wide = inner - scroll::BAR_WIDTH - 4.0;
        let at = egui::pos2((corner.x - width).max(screen.left() + MARGIN), corner.y);
        let frame = egui::Frame::new()
            .fill(colors.ui)
            .stroke(Stroke::new(1.0, colors.border))
            .corner_radius(10.0 * ZOOM)
            .inner_margin(egui::Margin::same(PAD as i8))
            .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(110) });
        let small = widgets::font(12.0 * ZOOM);
        let muted = colors.fg.gamma_multiply(0.65);
        let row_font = widgets::font(13.0 * ZOOM);
        let row_pad = egui::vec2(10.0, 5.0) * ZOOM;
        let big_pad = egui::vec2(10.0, 7.0) * ZOOM;
        let radius = 8.0 * ZOOM;
        let (mut close, mut reset_keys, mut library_request, mut voice_request) = (false, false, None, None);
        let area = egui::Area::new(egui::Id::unique("settings window")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(inner);
                ui.set_max_height((room - 2.0 * (PAD + 1.0)).max(60.0));
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                // Title and close box.
                let (row, _) = ui.allocate_exact_size(egui::vec2(inner, CLOSE), egui::Sense::hover());
                let title = widgets::text(ui, "Settings", widgets::bold(16.0 * ZOOM), inner - CLOSE, 1);
                ui.painter().galley(egui::pos2(row.left(), row.center().y - title.size().y / 2.0), title, colors.fg);
                let cross = egui::Rect::from_min_size(egui::pos2(row.right() - CLOSE, row.top()), egui::Vec2::splat(CLOSE));
                if widgets::close(ui, cross, egui::Id::unique("settings window close"), icons, colors.border, colors).clicked() {
                    close = true;
                }
                ui.add_space(12.0);
                egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                    ui.set_width(wide);
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    library::put(ui, "Shortcuts", widgets::bold(14.0 * ZOOM), wide, 1, colors.fg);
                    ui.add_space(4.0);
                    library::put(ui, "Click a key, then press the new one. Ctrl, Alt or Shift can go with it. Esc cancels.", small.clone(), wide, 3, muted);
                    ui.add_space(10.0);
                    // Row height = button height.
                    let height = widgets::text(ui, "Ag", row_font.clone(), 100.0, 1).size().y + 2.0 * row_pad.y;
                    let label_width = (wide - KEY_BUTTON - 8.0).max(40.0);
                    for action in keys::ALL {
                        let on = self.capture == Some(action);
                        let shown = if on { "Press a key\u{2026}".to_owned() } else { keys::text(keys::get(action)) };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                            let name = widgets::text(ui, action.label(), row_font.clone(), label_width, 1);
                            let (rect, _) = ui.allocate_exact_size(egui::vec2(label_width, height), egui::Sense::hover());
                            ui.painter().galley(egui::pos2(rect.left(), rect.center().y - name.size().y / 2.0), name, colors.fg);
                            let (fill, edge) = if on { (theme::ACCENT.gamma_multiply(0.2), theme::ACCENT) } else { (Color32::TRANSPARENT, colors.border) };
                            if widgets::button(ui, &shown, row_font.clone(), row_pad, radius, Some(KEY_BUTTON), fill, edge, colors.fg).clicked() {
                                self.capture = if on { None } else { Some(action) };
                                self.refused = None;
                                self.armed = 0;
                            }
                        });
                        ui.add_space(4.0);
                    }
                    if let Some(why) = &self.refused {
                        ui.add_space(2.0);
                        library::put(ui, why, small.clone(), wide, 2, theme::RED);
                    }
                    ui.add_space(8.0);
                    let waiting = self.armed == KEYS_MARK;
                    let (text, edge) = if waiting { ("Press again to reset the keys", theme::RED) } else { ("Reset keys", colors.border) };
                    if widgets::danger(ui, text, small.clone(), big_pad, radius, Some(wide), Color32::TRANSPARENT, edge, colors.fg).clicked() {
                        if waiting {
                            reset_keys = true;
                            self.armed = 0;
                        } else {
                            self.armed = KEYS_MARK;
                        }
                    }
                    ui.add_space(4.0);
                    library::put(ui, "Every key goes back to its default.", widgets::font(11.0 * ZOOM), wide, 2, muted);
                    ui.add_space(12.0);
                    let (line, _) = ui.allocate_exact_size(egui::vec2(wide, 1.0), egui::Sense::hover());
                    ui.painter().rect_filled(line, 0.0, colors.sep);
                    ui.add_space(12.0);
                    library::put(ui, "Library", widgets::bold(14.0 * ZOOM), wide, 1, colors.fg);
                    ui.add_space(12.0);
                    library_request = library::settings_rows(ui, &mut self.armed, colors, wide);
                    let (line, _) = ui.allocate_exact_size(egui::vec2(wide, 1.0), egui::Sense::hover());
                    ui.painter().rect_filled(line, 0.0, colors.sep);
                    ui.add_space(12.0);
                    library::put(ui, "Read aloud", widgets::bold(14.0 * ZOOM), wide, 1, colors.fg);
                    ui.add_space(12.0);
                    library::put(ui, "Voice folder: onnxruntime.dll and paradee.onnx.", small.clone(), wide, 2, muted);
                    ui.add_space(4.0);
                    library::put(ui, &voice.folder().to_string_lossy(), small.clone(), wide, 3, colors.fg.gamma_multiply(0.9));
                    ui.add_space(8.0);
                    if widgets::button(ui, "Change folder\u{2026}", small.clone(), big_pad, radius, Some(wide), Color32::TRANSPARENT, colors.border, colors.fg).clicked() {
                        voice_request = Some(Request::VoiceFolder);
                    }
                    if voice.chosen.is_some() {
                        ui.add_space(4.0);
                        if widgets::button(ui, "Use the default folder", small.clone(), big_pad, radius, Some(wide), Color32::TRANSPARENT, colors.border, colors.fg).clicked() {
                            voice_request = Some(Request::DefaultVoiceFolder);
                        }
                    }
                    ui.add_space(4.0);
                    library::put(ui, "A different onnxruntime.dll is used after a restart.", widgets::font(11.0 * ZOOM), wide, 2, muted);
                });
            });
        });
        self.rect = Some(area.response.rect);
        if reset_keys {
            keys::reset();
            self.capture = None;
            self.refused = None;
            request = Some(Request::Keys);
        }
        if let Some(action) = library_request {
            request = Some(Request::Library(action));
        }
        if voice_request.is_some() {
            request = voice_request;
        }
        if close {
            self.close();
        }
        request
    }
}
