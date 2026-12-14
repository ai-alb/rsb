//! The read aloud dialog (html `#vp`: markup 381-395, CSS 83-129, 168-175, 198, 238-245): voice, voice folder, speed, volume.
//! Top right under the bar. It stays open until its cross is pressed: no press outside, no Esc, no other panel closes it
//! (html 2746). Rows as the html `7h` rule makes them: 10 px above and below, a `--sep` line between. The Pronunciation row
//! is a button: the list has a panel of its own (`pronbox.rs`, user 2026-12-15).

use std::time::Instant;

use eframe::egui::{self, Color32, Stroke};

use crate::blank;
use crate::display::{self, BORDER, NAME_GAP, RADIUS, TEXT};
use crate::icons::Icons;
use crate::theme::{self, Colors, ZOOM};
use crate::voice::{self, Voice};
use crate::{library, widgets, App};

/// Width (html 320) and padding (html 14), zoomed; the gap under the bar (html `--bh` + 9 px) and to the window bottom.
const WIDTH: f32 = 320.0 * ZOOM;
const PAD: f32 = 14.0 * ZOOM;
const TOP: f32 = 9.0 * ZOOM;
const BOTTOM: f32 = 10.0;
/// The close box (html `#vx`, 28 px).
const CLOSE: f32 = 28.0 * ZOOM;
/// The display settings panel (html 330 wide, 10 from the edge) leaves the dialog this much room (html `right:350px`).
const BESIDE: f32 = 350.0 * ZOOM;

/// What the dialog asks the app to do.
pub enum Request {
    /// Ask for the voice folder.
    Folder,
    /// Back to the default voice folder.
    DefaultFolder,
    /// Open the pronunciation list.
    Pronunciation,
}

#[derive(Default)]
pub struct ReadBox {
    pub open: bool,
    /// Where the dialog was last drawn.
    rect: Option<egui::Rect>,
}

impl ReadBox {
    /// The pointer is on the dialog: the wheel is its, not the book's.
    pub fn hovered(&self, ctx: &egui::Context) -> bool {
        self.rect.is_some_and(|r| ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| r.contains(p))))
    }

    /// The left edge of the dialog while it is open.
    pub fn left(&self) -> Option<f32> {
        self.rect.filter(|_| self.open).map(|r| r.left())
    }

    /// Shows the dialog from `from` (lower edge of the bar) downwards. `beside`: the display settings are open too.
    pub fn show(&mut self, ctx: &egui::Context, from: f32, beside: bool, icons: &Icons, colors: &Colors, voice: &mut Voice) -> Option<Request> {
        if !self.open {
            self.rect = None;
            return None;
        }
        let screen = ctx.content_rect();
        let width = WIDTH.min(screen.width() - 20.0).max(100.0);
        // Next to the display settings, as html does, unless the window is narrow.
        let right = if beside && screen.width() > 700.0 { BESIDE } else { 10.0 * ZOOM };
        let at = egui::pos2((screen.right() - width - right).max(screen.left() + 4.0), from + TOP);
        let pad = PAD.round();
        let frame = egui::Frame::new()
            .fill(colors.ui)
            .stroke(Stroke::new(BORDER, colors.border))
            .corner_radius(10.0 * ZOOM)
            .inner_margin(egui::Margin::same(pad as i8))
            .shadow(egui::Shadow { offset: [0, 10], blur: 29, spread: 0, color: Color32::from_black_alpha(119) });
        let room = (screen.bottom() - BOTTOM - at.y - 2.0 * (pad + BORDER)).max(80.0);
        let inner = width - 2.0 * (pad + BORDER);
        let (mut request, mut close) = (None, false);
        let (mut pick, mut speed, mut volume, mut highlight) = (voice.pick, voice::speed(), voice::volume(), voice::highlight());
        let folder = voice.folder();
        let missing: Vec<&str> = voice::FILES.into_iter().filter(|name| !folder.join(name).is_file()).collect();
        let area = egui::Area::new(egui::Id::unique("read aloud dialog")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(inner);
                ui.set_max_height(room);
                ui.style_mut().override_font_id = Some(widgets::font(TEXT));
                ui.spacing_mut().button_padding = egui::vec2(8.0 * ZOOM, 5.0 * ZOOM);
                // Boxes and buttons take the book background, sliders the accent colour (html `--bg`, `accent-color`).
                let radius: egui::CornerRadius = RADIUS.into();
                let visuals = ui.visuals_mut();
                visuals.selection.bg_fill = theme::ACCENT;
                for state in [&mut visuals.widgets.inactive, &mut visuals.widgets.hovered, &mut visuals.widgets.active, &mut visuals.widgets.open] {
                    state.weak_bg_fill = colors.bg;
                    state.corner_radius = radius;
                }
                egui::ScrollArea::vertical().id_salt("read aloud list").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0 * ZOOM, 0.0);
                    let wide = ui.available_width();
                    // Title (html `#vh`: h4 13 px, 85 %) and the close box.
                    let (row, _) = ui.allocate_exact_size(egui::vec2(wide, CLOSE), egui::Sense::hover());
                    let title = widgets::text(ui, "Read aloud", widgets::bold(13.0 * ZOOM), wide - CLOSE, 1);
                    ui.painter().galley(egui::pos2(row.left(), row.center().y - title.size().y / 2.0), title, colors.fg.gamma_multiply(0.85));
                    let cross = egui::Rect::from_min_size(egui::pos2(row.right() - CLOSE, row.top()), egui::Vec2::splat(CLOSE));
                    if widgets::close(ui, cross, egui::Id::unique("read aloud close"), icons, colors.border, colors).clicked() {
                        close = true;
                    }
                    display::split(ui, colors, true);
                    // Voice.
                    ui.label(egui::RichText::new("Voice").font(widgets::bold(TEXT)));
                    ui.add_space(NAME_GAP);
                    let list = egui::ComboBox::from_id_salt("read aloud voice")
                        .selected_text(voice::VOICES[pick.min(voice::VOICES.len() - 1)].name)
                        .width(ui.available_width() - 8.0)
                        .popup_style(egui::style::StyleModifier::new(display::list_style(colors)))
                        .show_ui(ui, |ui| {
                            for (i, choice) in voice::VOICES.iter().enumerate() {
                                ui.selectable_value(&mut pick, i, choice.name);
                            }
                        });
                    // Alt + wheel up: the voice above (html wheel handler on `#vp`).
                    let n = display::alt_wheel_list(ui, list.response.rect);
                    pick = (pick as i32 - n).clamp(0, voice::VOICES.len() as i32 - 1) as usize;
                    display::split(ui, colors, true);
                    // Where the voice files are, and whether they are all there (html `#tvn`, `#tfr`).
                    let small = widgets::font(12.0 * ZOOM);
                    let muted = colors.fg.gamma_multiply(0.7);
                    library::put(ui, &folder.to_string_lossy(), small.clone(), wide, 3, colors.fg.gamma_multiply(0.9));
                    ui.add_space(4.0 * ZOOM);
                    let status = if missing.is_empty() { "All voice files found.".to_owned() } else { format!("Not in this folder: {}.", missing.join(", ")) };
                    library::put(ui, &status, small.clone(), wide, 4, if missing.is_empty() { muted } else { theme::RED });
                    ui.add_space(6.0 * ZOOM);
                    let pad = egui::vec2(10.0, 5.0) * ZOOM;
                    if widgets::button(ui, "Choose voice folder\u{2026}", widgets::font(TEXT), pad, RADIUS, Some(wide), colors.bg, colors.border, colors.fg).clicked() {
                        request = Some(Request::Folder);
                    }
                    if voice.chosen.is_some() {
                        ui.add_space(4.0 * ZOOM);
                        if widgets::button(ui, "Use the default folder", widgets::font(TEXT), pad, RADIUS, Some(wide), colors.bg, colors.border, colors.fg).clicked() {
                            request = Some(Request::DefaultFolder);
                        }
                    }
                    ui.add_space(4.0 * ZOOM);
                    library::put(ui, "A different onnxruntime.dll is used after a restart.", widgets::font(11.0 * ZOOM), wide, 2, muted);
                    display::split(ui, colors, true);
                    // Speed and volume.
                    display::row(ui, colors, "Speed", &mut speed, voice::SPEED, 0.05, " \u{d7}");
                    display::split(ui, colors, true);
                    display::row(ui, colors, "Volume", &mut volume, voice::VOLUME, 5.0, " %");
                    display::split(ui, colors, true);
                    // How the word being read is marked (html `#hls`).
                    ui.label(egui::RichText::new("Highlight").font(widgets::bold(TEXT)));
                    ui.add_space(NAME_GAP);
                    let marks = egui::ComboBox::from_id_salt("read aloud highlight")
                        .selected_text(voice::HIGHLIGHTS[highlight.min(voice::HIGHLIGHTS.len() - 1)])
                        .width(ui.available_width() - 8.0)
                        .popup_style(egui::style::StyleModifier::new(display::list_style(colors)))
                        .show_ui(ui, |ui| {
                            for (i, name) in voice::HIGHLIGHTS.iter().enumerate() {
                                ui.selectable_value(&mut highlight, i, *name);
                            }
                        });
                    let n = display::alt_wheel_list(ui, marks.response.rect);
                    highlight = (highlight as i32 - n).clamp(0, voice::HIGHLIGHTS.len() as i32 - 1) as usize;
                    display::split(ui, colors, true);
                    ui.label(egui::RichText::new("Pronunciation").font(widgets::bold(TEXT)));
                    ui.add_space(NAME_GAP);
                    let pad = egui::vec2(10.0, 5.0) * ZOOM;
                    if widgets::button(ui, "Word list\u{2026}", widgets::font(TEXT), pad, RADIUS, Some(wide), colors.bg, colors.border, colors.fg).clicked() {
                        request = Some(Request::Pronunciation);
                    }
                    display::split(ui, colors, true);
                    // The last row (html `#wh2`): 12 px, 70 %.
                    let tip = "Tip: Alt + scroll over Voice, Speed or Volume changes them. This pane stays open until you press \u{d7}.";
                    library::put(ui, tip, small, wide, 5, muted);
                });
            });
        });
        self.rect = Some(area.response.rect);
        voice.pick = pick;
        voice::set_speed(speed);
        voice::set_volume(volume);
        voice::set_highlight(highlight);
        if close {
            self.open = false;
        }
        request
    }
}

impl App {
    /// Writes what was typed in the pronunciation list panel.
    pub fn save_pron(&mut self) {
        if let Err(e) = self.pronbox.save(self.db.as_ref()) {
            self.message = Some((e, Instant::now()));
        }
    }

    /// The panel changed the stored list: the voice takes the new rules for what it makes from now on.
    pub fn pron_changed(&mut self, changed: Result<bool, String>) {
        match changed {
            Ok(true) => self.load_pron(),
            Ok(false) => {}
            Err(e) => self.message = Some((e, Instant::now())),
        }
    }

    /// The pronunciation rules of the global list and of this book go to the voice (`pron.rs`).
    fn load_pron(&mut self) {
        self.save_pron();
        crate::pron::set(crate::pron::load(self.db.as_ref(), self.path.as_deref()));
    }

    /// The play button and its key: pause or go on while the voice reads, else read from the top block on screen.
    pub fn toggle_reading(&mut self, ctx: &egui::Context) {
        if self.voice.busy() {
            self.voice.toggle_pause();
        } else if let Some(book) = &self.book {
            if book.partial {
                self.message = Some(("Still loading the book.".to_owned(), Instant::now()));
            } else {
                let blocks = book.blocks.iter().enumerate().map(|(i, b)| (i, blank::spoken(book, b))).collect();
                self.voice.book = self.path.clone();
                self.load_pron();
                self.voice.start(ctx, blocks, self.top, None);
            }
        }
    }

    /// A click on a word (html `ttsClick`): while the voice reads or is paused it goes on from there. With Alt it starts there.
    pub fn read_from(&mut self, ctx: &egui::Context, block: usize, byte: usize, alt: bool) {
        if self.voice.busy() {
            self.voice.seek(block, byte);
        } else if let Some(book) = self.book.as_ref().filter(|_| alt) {
            if book.partial {
                self.message = Some(("Still loading the book.".to_owned(), Instant::now()));
            } else {
                let blocks = book.blocks.iter().enumerate().map(|(i, b)| (i, blank::spoken(book, b))).collect();
                self.voice.book = self.path.clone();
                self.load_pron();
                self.voice.start(ctx, blocks, block, Some(byte));
            }
        }
    }
}
