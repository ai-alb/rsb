//! The top bar (html `#bar`): contents, bookmark, open, library | title | percent read, recent books.

use eframe::egui;

use crate::icons::{self, Icons};
use crate::keys::{self, Action};
use crate::look;
use crate::theme::{self, Colors};
use crate::widgets;

/// `--sol-violet`: the border of the voice box (html `#bar #tvw`).
const VIOLET: egui::Color32 = egui::Color32::from_rgb(0x6c, 0x71, 0xc4);

/// Bar height in points: the button plus 6 px of padding above and below (zoomed), and the line.
pub const HEIGHT: f32 = 56.0;
/// Room for the time left and the percent ("99 min · 100%"), and the space after it.
const PERCENT_WIDTH: f32 = 9.0 * 13.0 * theme::ZOOM;
const PERCENT_GAP: f32 = 8.0 * theme::ZOOM;
const GAP: f32 = 4.0 * theme::ZOOM;
/// Left margin of the search button (html `#bq`), after the hairline that splits the groups.
const SEARCH_MARGIN: f32 = 8.0 * theme::ZOOM;
/// Space after the percent, besides the usual gap: html 8 (`#pct` margin) + 4 (gap) + 8 (`#bq` margin) = 24 px in all,
/// the 4 px of the empty theme button slot (`#qt`) in between included.
const TO_SEARCH: f32 = PERCENT_GAP + GAP + SEARCH_MARGIN;
/// Hairline before the search button: 7 px left of it, 7 px short of its top and bottom (html 8a `#bq::before`).
const HAIRLINE: f32 = 7.0 * theme::ZOOM;

#[derive(Clone, Copy, PartialEq)]
pub enum Press {
    Contents,
    Bookmark,
    Open,
    Library,
    Recents,
    Search,
    Display,
    /// The waveform button: opens the read aloud dialog (and the voice box does too).
    Voice,
    /// Read aloud / Pause / Resume.
    Play,
    Stop,
    Theme,
    Settings,
}

/// What the bookmark button shows for a moment after a press.
#[derive(Clone, Copy)]
pub enum Flash {
    Added,
    Removed,
    Failed,
}

/// What the bar shows. `percent` is None while no book is open.
pub struct State<'a> {
    pub title: &'a str,
    pub percent: Option<usize>,
    /// Minutes of reading left in the chapter.
    pub left: Option<usize>,
    pub contents_open: bool,
    pub recents_open: bool,
    pub search_open: bool,
    pub display_open: bool,
    /// The voice is reading (or paused), and whether it is paused.
    pub reading: bool,
    pub paused: bool,
    /// The read aloud dialog is open.
    pub read_open: bool,
    /// The voice in use: full name (tooltip), short name (voice box).
    pub voice_name: &'a str,
    pub voice_short: &'a str,
    pub settings_open: bool,
    /// Index of the current theme (`look::THEMES`).
    pub theme: usize,
    pub has_recents: bool,
    /// The bookmark button shows the result of the last press.
    pub flash: Option<Flash>,
}

#[derive(Default)]
pub struct Out {
    pub press: Option<Press>,
    /// The pointer is on the theme button: the wheel is its, not the book's.
    pub theme_hover: bool,
    /// Themes to step this frame (the wheel over the theme button): down = forward, up = back.
    pub theme_wheel: i32,
    /// The pointer is on the voice box: the wheel is its, not the book's.
    pub voice_hover: bool,
    /// Voices to step this frame (the wheel over the voice box): down = next.
    pub voice_wheel: i32,
    /// Lower edge of the bar: the panels start here.
    pub bottom: f32,
    /// Lower edge of the part of the bar still in view: the contents panel starts here (html `#tt` padding follows the bar).
    pub visible: f32,
    /// Where the recent books button is.
    pub recents: Option<egui::Rect>,
    /// Where the contents button is.
    pub contents: Option<egui::Rect>,
    /// Where the display settings button is.
    pub display: Option<egui::Rect>,
    /// Where the search button is.
    pub search: Option<egui::Rect>,
    /// Where the settings button is.
    pub settings: Option<egui::Rect>,
}

/// `gone`: how much of the bar has slid up out of the window, 0 (all in view) to 1 (all gone). The book starts under
/// the part still in view (html: the bar is fixed over the book and slides with `translateY`).
pub fn show(ui: &mut egui::Ui, icons: &Icons, colors: &Colors, state: &State, gone: f32) -> Out {
    let mut out = Out::default();
    // Tooltips name the key the user has set.
    let tip = |what: &str, action: Action| format!("{what} ({})", keys::text(keys::get(action)));
    let hidden = HEIGHT * gone.clamp(0.0, 1.0);
    let full = ui.available_rect_before_wrap();
    if hidden < HEIGHT {
        egui::Panel::top("bar space").exact_size(HEIGHT - hidden).frame(egui::Frame::NONE).show_separator_line(false).show(ui, |_| {});
    }
    let slid = egui::Rect::from_min_max(egui::pos2(full.left(), full.top() - hidden), full.right_bottom());
    let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(slid));
    let ui = &mut bar;
    let frame = egui::Frame::new().fill(colors.ui).inner_margin(egui::Margin::symmetric(14, 7));
    let panel = egui::Panel::top("bar").exact_size(HEIGHT).frame(frame).show(ui, |ui| {
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let response = icons::button(ui, &icons.toc, &tip("Contents", Action::Contents), state.contents_open, None, colors);
            out.contents = Some(response.rect);
            if response.clicked() {
                out.press = Some(Press::Contents);
            }
            let (icon, ink) = match state.flash {
                Some(Flash::Added) => (&icons.bookmark_solid, Some(theme::ACCENT)),
                Some(Flash::Removed) => (&icons.bookmark, Some(theme::ACCENT)),
                Some(Flash::Failed) => (&icons.err, Some(theme::RED)),
                None => (&icons.bookmark, None),
            };
            if icons::button(ui, icon, &tip("Bookmark here, press again to remove", Action::Bookmark), false, ink, colors).clicked() {
                out.press = Some(Press::Bookmark);
            }
            if icons::button(ui, &icons.open, "Open a book", false, None, colors).clicked() {
                out.press = Some(Press::Open);
            }
            if icons::button(ui, &icons.library, "Library", false, None, colors).clicked() {
                out.press = Some(Press::Library);
            }
            // After Open, before the title (html `#tvw`, order in the markup 333).
            let voice = voice_box(ui, state, colors);
            if voice.clicked() {
                out.press = Some(Press::Voice);
            }
            if voice.hovered() {
                out.voice_hover = true;
                out.voice_wheel = wheel_steps(ui, "voice wheel");
            }
            // Right of the title: percent, then search | display, recents (html order `#pct #qt #bq .. #bs #br`), then settings.
            let recents_room = if state.has_recents { icons::BOX + GAP } else { 0.0 };
            let right = PERCENT_WIDTH + 2.0 * GAP + TO_SEARCH + icons::BOX + GAP + 2.0 * icons::BOX + recents_room + 2.0 * (icons::BOX + GAP) + 2.0 * (icons::BOX + GAP) + SEARCH_MARGIN + GAP;
            let room = (ui.available_width() - right - GAP).max(0.0);
            let (space, _) = ui.allocate_exact_size(egui::vec2(room, icons::BOX), egui::Sense::hover());
            let font = egui::FontId::new(18.0 * theme::ZOOM, egui::FontFamily::Name("title".into()));
            let title = widgets::text(ui, state.title, font, room - 16.0, 1);
            if room > 16.0 {
                // At the centre of the window; as near to it as the buttons allow.
                let size = title.size();
                let (lo, hi) = (space.left() + size.x / 2.0, space.right() - size.x / 2.0);
                let x = if lo <= hi { ui.ctx().content_rect().center().x.clamp(lo, hi) } else { space.center().x };
                ui.painter().galley(egui::pos2(x - size.x / 2.0, space.center().y - size.y / 2.0), title, colors.fg.gamma_multiply(0.95));
            }
            let (percent, _) = ui.allocate_exact_size(egui::vec2(PERCENT_WIDTH, icons::BOX), egui::Sense::hover());
            if let Some(p) = state.percent {
                let ink = colors.fg.gamma_multiply(0.75);
                let shown = state.left.map_or_else(|| format!("{p}%"), |m| format!("{m} min \u{b7} {p}%"));
                ui.painter().text(percent.right_center(), egui::Align2::RIGHT_CENTER, shown, widgets::font(13.0 * theme::ZOOM), ink);
            }
            // html `#pct` margin 8, then the theme button (`#qt`), then the margin of the search button.
            ui.add_space(PERCENT_GAP);
            let (shape, now, next) = (
                [&icons.theme_dark, &icons.theme_normal, &icons.theme_bright][state.theme.min(2)],
                look::THEMES[state.theme.min(2)].0,
                look::THEMES[(state.theme + 1) % 3].0,
            );
            let theme_button = icons::button(ui, shape, &format!("Theme: {now} (click or turn the wheel to change; next: {next})"), false, None, colors);
            if theme_button.clicked() {
                out.press = Some(Press::Theme);
            }
            if theme_button.hovered() {
                out.theme_hover = true;
                out.theme_wheel = wheel_steps(ui, "theme wheel");
            }
            ui.add_space(SEARCH_MARGIN);
            let search = icons::button(ui, &icons.find, &tip("Search in book", Action::Search), state.search_open, None, colors);
            out.search = Some(search.rect);
            let x = search.rect.left() - HAIRLINE;
            ui.painter().vline(x, egui::Rangef::new(search.rect.top() + HAIRLINE, search.rect.bottom() - HAIRLINE), egui::Stroke::new(1.0, colors.sep));
            if search.clicked() {
                out.press = Some(Press::Search);
            }
            // Read aloud (html `#bp #bst #bv`): a hairline and 8 px before Play as before Search (CSS 269-270). The Play icon
            // shows what a press does; Stop is dim until the voice reads (CSS 165).
            ui.add_space(SEARCH_MARGIN);
            let (shape, tip_play) = match (state.reading, state.paused) {
                (true, false) => (&icons.pause, format!("Pause ({}), {} {} skip", keys::text(keys::get(Action::ReadAloud)), keys::text(keys::get(Action::PrevSentence)), keys::text(keys::get(Action::NextSentence)))),
                (true, true) => (&icons.play, tip("Resume", Action::ReadAloud)),
                (false, _) => (&icons.play, tip("Read aloud", Action::ReadAloud)),
            };
            let play = icons::button(ui, shape, &tip_play, state.reading && !state.paused, None, colors);
            let x = play.rect.left() - HAIRLINE;
            ui.painter().vline(x, egui::Rangef::new(play.rect.top() + HAIRLINE, play.rect.bottom() - HAIRLINE), egui::Stroke::new(1.0, colors.sep));
            if play.clicked() {
                out.press = Some(Press::Play);
            }
            if state.reading {
                if icons::button(ui, &icons.stop, &tip("Stop", Action::StopReading), false, None, colors).clicked() {
                    out.press = Some(Press::Stop);
                }
            } else {
                icons::button_off(ui, &icons.stop, colors);
            }
            if icons::button(ui, &icons.voice, "Read aloud settings", state.read_open, None, colors).clicked() {
                out.press = Some(Press::Voice);
            }
            let display = icons::button(ui, &icons.display, "Display settings", state.display_open, None, colors);
            out.display = Some(display.rect);
            if display.clicked() {
                out.press = Some(Press::Display);
            }
            if state.has_recents {
                let response = icons::button(ui, &icons.recent, &tip("Recent books", Action::Recents), state.recents_open, None, colors);
                out.recents = Some(response.rect);
                if response.clicked() {
                    out.press = Some(Press::Recents);
                }
            }
            // Right of the recent books: the settings window (user 2026-12-13).
            let gear = icons::button(ui, &icons.gear, &tip("Settings", Action::Settings), state.settings_open, None, colors);
            out.settings = Some(gear.rect);
            if gear.clicked() {
                out.press = Some(Press::Settings);
            }
        });
    });
    // The panels under the bar stay where they are when the bar slides away (html `--bh`).
    out.bottom = panel.response.rect.bottom() + hidden;
    out.visible = panel.response.rect.bottom();
    out
}

/// The voice box (html `#tvw`, CSS 18-20 and 213-216): the short voice name and a chevron in a violet outline. Padding 4 px
/// above and below, 8 left and 22 right; at most 170 px wide.
fn voice_box(ui: &mut egui::Ui, state: &State, colors: &Colors) -> egui::Response {
    let font = widgets::font(14.0 * theme::ZOOM);
    let (pad, right, most) = (egui::vec2(8.0, 4.0) * theme::ZOOM, 22.0 * theme::ZOOM, 170.0 * theme::ZOOM);
    let label = widgets::text(ui, state.voice_short, font, most - pad.x - right - 2.0, 1);
    let size = egui::vec2((label.size().x + pad.x + right + 2.0).min(most), label.size().y + 2.0 * pad.y + 2.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let edge = theme::blend(VIOLET, colors.border, 0.5);
    ui.painter().rect(rect, 6.0 * theme::ZOOM, colors.bg, egui::Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    let at = egui::pos2(rect.left() + 1.0 + pad.x, rect.center().y - label.size().y / 2.0);
    ui.painter().galley(at, label, colors.fg);
    // The chevron: a 6 px square, right and bottom edges 1.5 px, turned 45 degrees, its centre 2 px above the box centre.
    let (c, arm) = (egui::pos2(rect.right() - 8.0 * theme::ZOOM - 3.0 * theme::ZOOM, rect.center().y - 2.0 * theme::ZOOM), 4.24 * theme::ZOOM);
    let stroke = egui::Stroke::new(1.5 * theme::ZOOM, colors.fg.gamma_multiply(0.7));
    let tip = c + egui::vec2(0.0, arm);
    ui.painter().line_segment([c + egui::vec2(-arm, 0.0), tip], stroke);
    ui.painter().line_segment([tip, c + egui::vec2(arm, 0.0)], stroke);
    response.on_hover_text(format!("Voice: {}. Scroll the wheel over it to change the voice. Click for the read aloud settings.", state.voice_name))
}

/// Whole wheel notches this frame, down = +1, up = -1. A touchpad's small steps add up until they make a notch.
fn wheel_steps(ui: &egui::Ui, name: &str) -> i32 {
    let notches = ui.input(|i| {
        i.events
            .iter()
            .map(|e| match e {
                egui::Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers, .. } if !modifiers.ctrl && !modifiers.command && !modifiers.shift => match unit {
                    egui::MouseWheelUnit::Point => delta.y / 60.0,
                    _ => delta.y,
                },
                _ => 0.0,
            })
            .sum::<f32>()
    });
    if notches == 0.0 {
        return 0;
    }
    let id = ui.scope_id().with(name);
    let whole = ui.data_mut(|d| {
        let kept = d.get_temp_mut_or_default::<f32>(id);
        *kept += notches;
        let whole = kept.trunc();
        *kept -= whole;
        whole
    });
    -(whole as i32)
}
