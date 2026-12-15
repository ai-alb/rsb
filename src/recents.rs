//! Recent books: the shared list state and the popup under the bar button (html `#rc`). The full page is `library.rs`.

use std::collections::HashMap;

use eframe::egui::{self, Color32, Stroke, StrokeKind};

use crate::db::Recent;
use crate::icons::Icons;
use crate::theme::{self, Colors};
use crate::{pictures, widgets};

/// Popup width (html `#rc`), zoomed.
const POPUP: f32 = 360.0 * theme::ZOOM;
/// Popup padding.
const POPUP_PAD: f32 = 7.0;
/// Cover as shown, before zoom; stored larger.
const COVER: egui::Vec2 = egui::vec2(32.0, 48.0);

pub enum Action {
    /// The "Open an EPUB" button.
    Pick,
    /// From the library back to the open book.
    Back,
    Open(String),
    Forget(String),
    Clear,
    /// Library settings: show the data folder, drop the stored covers, set every setting back to its default.
    OpenFolder,
    ClearCovers,
    ResetSettings,
    /// Forget which words the LLM copy has already asked about (v1.34).
    ClearChecked,
    /// The gear button of the library.
    Settings,
}

/// By (path, large).
pub type Covers = HashMap<(String, bool), Option<egui::TextureHandle>>;

pub struct Panel {
    pub list: Vec<Recent>,
    /// Covers as textures.
    pub covers: Covers,
    /// "Clear all" was pressed once and waits for a yes.
    pub confirm: bool,
    /// Where the popup was last drawn.
    pub popup_rect: Option<egui::Rect>,
    /// Library view: covers in a grid (else a list) and their size, 1.0 = `library::COVER`. Kept in the database.
    pub grid: bool,
    pub scale: f32,
    /// Where the library's gear button was last drawn.
    pub gear: Option<egui::Rect>,
}

impl Default for Panel {
    fn default() -> Panel {
        Panel { list: Vec::new(), covers: HashMap::new(), confirm: false, popup_rect: None, grid: true, scale: 1.0, gear: None }
    }
}

impl Panel {
    pub fn set(&mut self, list: Vec<Recent>) {
        // A cover texture stays when the book is still listed with the same stored picture (R43): it is not decoded again.
        let old = std::mem::replace(&mut self.list, list);
        let list = &self.list;
        self.covers.retain(|(path, _), _| match (old.iter().find(|r| r.path == *path), list.iter().find(|r| r.path == *path)) {
            (Some(a), Some(b)) => a.thumb == b.thumb,
            _ => false,
        });
        self.confirm = false;
    }

    /// The big covers of the library are not needed while a book is read: free them.
    pub fn drop_large(&mut self) {
        if self.covers.keys().any(|k| k.1) {
            self.covers.retain(|k, _| !k.1);
        }
    }

    /// The pointer is over the popup: the wheel belongs to it, not to the book.
    pub fn hovered(&self, ctx: &egui::Context) -> bool {
        self.popup_rect.is_some_and(|r| ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| r.contains(p))))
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
            if let Some(t) = cover(covers, ui.ctx(), book, false) {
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
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if let Some(a) = clear_all(ui, confirm, colors, zoom, edge) {
                    action = Some(a);
                }
            });
        }
        action
    }
}

/// The cover of `book` as a texture, made on first use. `large`: as stored (library), else shrunk for the popup.
pub fn cover(covers: &mut Covers, ctx: &egui::Context, book: &Recent, large: bool) -> Option<egui::TextureHandle> {
    covers
        .entry((book.path.clone(), large))
        .or_insert_with(|| {
            let data = book.thumb.as_deref()?;
            let image = if large { pictures::decode(data)? } else { pictures::small(data)? };
            Some(ctx.load_texture(format!("cover {} {large}", book.path), image, egui::TextureOptions::LINEAR))
        })
        .clone()
}

/// "Clear all", then the yes / cancel pair.
pub fn clear_all(ui: &mut egui::Ui, confirm: &mut bool, colors: &Colors, zoom: f32, edge: Color32) -> Option<Action> {
    let mut action = None;
    let font = widgets::font(12.0 * zoom);
    let small = egui::vec2(8.0 * zoom, 4.0 * zoom);
    if !*confirm {
        if widgets::danger(ui, "Clear all", font, small, 6.0 * zoom, None, Color32::TRANSPARENT, edge, colors.fg).clicked() {
            *confirm = true;
        }
    } else {
        if widgets::danger(ui, "Yes, clear all (positions too)", font.clone(), small, 6.0 * zoom, None, Color32::TRANSPARENT, theme::RED, colors.fg).clicked() {
            action = Some(Action::Clear);
        }
        if widgets::button(ui, "Cancel", font, small, 6.0 * zoom, None, Color32::TRANSPARENT, edge, colors.fg).clicked() {
            *confirm = false;
        }
    }
    action
}
