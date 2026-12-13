//! Recent books: the start page (html `#hello`) and the popup under the bar button (html `#rc`).

use std::collections::HashMap;

use eframe::egui::{self, Color32, Stroke, StrokeKind};

use crate::db::Recent;
use crate::icons::Icons;
use crate::theme::{self, Colors};
use crate::{pictures, widgets};

/// Start page column (html `#rl`), zoomed.
const COLUMN: f32 = 420.0 * theme::ZOOM;
/// Popup width (html `#rc`), zoomed.
const POPUP: f32 = 360.0 * theme::ZOOM;
/// Popup padding.
const POPUP_PAD: f32 = 7.0;
/// Cover as shown, before zoom; stored larger.
const COVER: egui::Vec2 = egui::vec2(32.0, 48.0);

pub enum Action {
    /// The "Open an EPUB" button.
    Pick,
    Open(String),
    Forget(String),
    Clear,
}

#[derive(Default)]
pub struct Panel {
    pub list: Vec<Recent>,
    /// Covers as textures, by path.
    covers: HashMap<String, Option<egui::TextureHandle>>,
    /// "Clear all" was pressed once and waits for a yes.
    confirm: bool,
    /// Height of the start page last frame, to centre it.
    height: f32,
    /// Where the popup was last drawn.
    pub popup_rect: Option<egui::Rect>,
}

impl Panel {
    pub fn set(&mut self, list: Vec<Recent>) {
        self.list = list;
        self.covers.clear();
        self.confirm = false;
    }

    /// The pointer is over the popup: the wheel belongs to it, not to the book.
    pub fn hovered(&self, ctx: &egui::Context) -> bool {
        self.popup_rect.is_some_and(|r| ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| r.contains(p))))
    }

    /// The page shown while no book is open, centred both ways.
    pub fn start(&mut self, ui: &mut egui::Ui, icons: &Icons, colors: &Colors) -> Option<Action> {
        let mut action = None;
        egui::ScrollArea::vertical().id_salt("start page").auto_shrink([false, false]).show(ui, |ui| {
            let width = COLUMN.min(ui.available_width() - 40.0).max(200.0);
            let margin = ((ui.available_width() - width) / 2.0).max(0.0);
            let top = ((ui.clip_rect().height() - self.height) / 2.0).max(16.0);
            ui.add_space(top);
            let page = ui.horizontal_top(|ui| {
                ui.add_space(margin);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 14.0 * theme::ZOOM;
                    ui.vertical_centered(|ui| {
                        let ink = colors.fg.gamma_multiply(0.9);
                        if widgets::button(ui, "Open an EPUB", widgets::font(16.0 * theme::ZOOM), egui::vec2(22.0, 10.0) * theme::ZOOM, 8.0 * theme::ZOOM, None, colors.ui, colors.line, ink).clicked() {
                            action = Some(Action::Pick);
                        }
                        hint(ui, width, colors);
                        if !self.list.is_empty() {
                            let ink = colors.fg.gamma_multiply(0.7);
                            ui.label(egui::RichText::new("Recent books").font(widgets::bold(12.0 * theme::ZOOM)).color(ink));
                        }
                    });
                    if !self.list.is_empty() {
                        ui.spacing_mut().item_spacing.y = 4.0 * theme::ZOOM;
                        if let Some(a) = self.rows(ui, icons, colors, theme::ZOOM, colors.line, None) {
                            action = Some(a);
                        }
                    }
                });
            });
            let height = page.response.rect.height();
            if (height - self.height).abs() > 0.5 {
                self.height = height;
                ui.ctx().request_repaint();
            }
        });
        action
    }

    /// The list over the open book, under the right end of the bar. `top`: lower edge of the bar.
    pub fn popup(&mut self, ctx: &egui::Context, icons: &Icons, colors: &Colors, top: f32, current: Option<&str>) -> Option<Action> {
        let mut action = None;
        let screen = ctx.content_rect();
        let width = POPUP.min(screen.width() - 20.0);
        let at = egui::pos2(screen.right() - width - 10.0 * theme::ZOOM, top + 3.0);
        let frame = egui::Frame::new()
            .fill(colors.ui)
            .stroke(Stroke::new(1.0, colors.border))
            .corner_radius(10.0 * theme::ZOOM)
            .inner_margin(egui::Margin::same(POPUP_PAD as i8))
            .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(110) });
        let area = egui::Area::new(egui::Id::unique("recents popup")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(width - 2.0 * POPUP_PAD - 2.0);
                let room = (screen.bottom() - top - 30.0).max(80.0);
                ui.set_max_height(room);
                egui::ScrollArea::vertical().id_salt("recents list").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    action = self.rows(ui, icons, colors, theme::ZOOM, colors.border, current);
                });
            });
        });
        self.popup_rect = Some(area.response.rect);
        action
    }

    /// One row per book (cover, title, percent and date, close box), then "Clear all".
    fn rows(&mut self, ui: &mut egui::Ui, icons: &Icons, colors: &Colors, zoom: f32, edge: Color32, current: Option<&str>) -> Option<Action> {
        let mut action = None;
        let Panel { list, covers, confirm, .. } = self;
        let cover_size = COVER * zoom;
        let close_size = 28.0 * zoom;
        let pad = egui::vec2(10.0 * zoom, 6.0 * zoom);
        for book in list.iter() {
            let width = ui.available_width();
            let body = width - close_size - 6.0;
            let text_left = pad.x + cover_size.x + 8.0 * zoom;
            let room = body - text_left - pad.x;
            let name = if book.title.is_empty() { &book.path } else { &book.title };
            let title = widgets::text(ui, name, widgets::bold(13.0 * zoom), room, 1);
            let open_now = if current == Some(book.path.as_str()) { " \u{00B7} open now" } else { "" };
            let detail = format!("{}% \u{00B7} opened {}{open_now}", book.percent, book.opened);
            let detail = widgets::text(ui, &detail, widgets::font(11.0 * zoom), room, 1);
            let height = cover_size.y.max(title.size().y + detail.size().y + 2.0) + 2.0 * pad.y;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
            let main = egui::Rect::from_min_size(rect.min, egui::vec2(body, height));
            let response = ui.interact(main, ui.scope_id().with(("recent", book.path.as_str())), egui::Sense::click());
            if response.hovered() {
                ui.painter().rect(main, 6.0 * zoom, Color32::TRANSPARENT, Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
            }
            let cover = covers.entry(book.path.clone()).or_insert_with(|| {
                let image = pictures::decode(book.thumb.as_deref()?)?;
                Some(ui.ctx().load_texture(format!("cover {}", book.path), image, egui::TextureOptions::LINEAR))
            });
            if let Some(t) = cover {
                let size = t.resolution_vec2();
                let fit = size * (cover_size.x / size.x).min(cover_size.y / size.y);
                let spot = egui::pos2(rect.left() + pad.x + cover_size.x / 2.0, rect.center().y);
                egui::Image::from_texture(egui::load::SizedTexture::new(t.id(), fit)).paint_at(ui, egui::Rect::from_center_size(spot, fit));
            }
            let x = rect.left() + text_left;
            let y = rect.center().y - (title.size().y + detail.size().y + 2.0) / 2.0;
            let below = y + title.size().y + 2.0;
            ui.painter().galley(egui::pos2(x, y), title, colors.fg);
            ui.painter().galley(egui::pos2(x, below), detail, colors.fg.gamma_multiply(0.65));
            if response.on_hover_text(&book.path).clicked() {
                action = Some(Action::Open(book.path.clone()));
            }
            let spot = egui::pos2(rect.right() - close_size / 2.0 - 2.0, rect.center().y);
            let cross = egui::Rect::from_center_size(spot, egui::Vec2::splat(close_size));
            if widgets::close(ui, cross, ui.scope_id().with(("forget", book.path.as_str())), icons, edge, colors).on_hover_text("Remove from the list").clicked() {
                action = Some(Action::Forget(book.path.clone()));
            }
        }
        if !list.is_empty() {
            let font = widgets::font(12.0 * zoom);
            let small = egui::vec2(8.0 * zoom, 4.0 * zoom);
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if !*confirm {
                    if widgets::button(ui, "Clear all", font, small, 6.0 * zoom, None, Color32::TRANSPARENT, edge, colors.fg).clicked() {
                        *confirm = true;
                    }
                } else {
                    if widgets::button(ui, "Yes, clear all (positions too)", font.clone(), small, 6.0 * zoom, None, Color32::TRANSPARENT, theme::RED, colors.fg).clicked() {
                        action = Some(Action::Clear);
                    }
                    if widgets::button(ui, "Cancel", font, small, 6.0 * zoom, None, Color32::TRANSPARENT, edge, colors.fg).clicked() {
                        *confirm = false;
                    }
                }
            });
        }
        action
    }
}

/// The help text under the button, keys in bold, centred. Only keys the app has.
fn hint(ui: &mut egui::Ui, width: f32, colors: &Colors) {
    let ink = colors.fg.gamma_multiply(0.55);
    let size = 12.0 * theme::ZOOM;
    let mut job = egui::text::LayoutJob::default();
    let parts = [
        ("or drop a file anywhere.\n", false),
        ("T", true),
        (" contents, ", false),
        ("M", true),
        (" bookmark here (again removes), ", false),
        ("B", true),
        (" back, ", false),
        ("O", true),
        (" recent books, ", false),
        ("F", true),
        (" fullscreen, ", false),
        ("Q", true),
        (" quit, ", false),
        ("Ctrl", true),
        (" + wheel page size.", false),
    ];
    for (part, strong) in parts {
        let font_id = if strong { widgets::bold(size) } else { widgets::font(size) };
        job.append(part, 0.0, egui::TextFormat { font_id, color: ink, line_height: Some(size * 1.5), ..Default::default() });
    }
    job.wrap.max_width = width.min(COLUMN);
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, galley.size().y), egui::Sense::hover());
    ui.painter().galley(rect.center_top(), galley, ink);
}
