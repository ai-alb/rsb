//! The recent books list: cover, title, percent read; remove one or all.

use std::collections::HashMap;

use eframe::egui;

use crate::db::Recent;
use crate::pictures;

/// Cover as shown (points); stored at twice this.
const COVER: egui::Vec2 = egui::vec2(48.0, 72.0);
const COLUMN: f32 = 700.0;

pub enum Action {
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
}

impl Panel {
    pub fn set(&mut self, list: Vec<Recent>) {
        self.list = list;
        self.covers.clear();
        self.confirm = false;
    }

    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = None;
        let Panel { list, covers, confirm } = self;
        egui::ScrollArea::vertical().id_salt("recents").auto_shrink([false, false]).show(ui, |ui| {
            let width = COLUMN.min(ui.available_width());
            let margin = (ui.available_width() - width) / 2.0;
            ui.horizontal_top(|ui| {
                ui.add_space(margin);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.add_space(16.0);
                    ui.label("Drop an EPUB file here.");
                    if list.is_empty() {
                        return;
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("Recent books");
                        if !*confirm {
                            if ui.button("Clear all").clicked() {
                                *confirm = true;
                            }
                        } else {
                            if ui.button("Yes, clear all (positions too)").clicked() {
                                action = Some(Action::Clear);
                            }
                            if ui.button("Cancel").clicked() {
                                *confirm = false;
                            }
                        }
                    });
                    ui.add_space(8.0);
                    for book in list.iter() {
                        ui.horizontal(|ui| {
                            let cover = covers.entry(book.path.clone()).or_insert_with(|| {
                                let image = pictures::decode(book.thumb.as_deref()?)?;
                                Some(ui.ctx().load_texture(format!("cover {}", book.path), image, egui::TextureOptions::LINEAR))
                            });
                            let (rect, _) = ui.allocate_exact_size(COVER, egui::Sense::hover());
                            if let Some(t) = cover {
                                let size = t.resolution_vec2();
                                let fit = size * (COVER.x / size.x).min(COVER.y / size.y);
                                egui::Image::from_texture(egui::load::SizedTexture::new(t.id(), fit)).paint_at(ui, egui::Rect::from_center_size(rect.center(), fit));
                            }
                            if ui.button("\u{00D7}").on_hover_text("Remove from the list").clicked() {
                                action = Some(Action::Forget(book.path.clone()));
                            }
                            let title = if book.title.is_empty() { &book.path } else { &book.title };
                            let text = format!("{title}  ({}%)", book.percent);
                            if ui.add(egui::Button::new(text).frame(false).truncate()).on_hover_text(&book.path).clicked() {
                                action = Some(Action::Open(book.path.clone()));
                            }
                        });
                    }
                });
            });
        });
        action
    }
}
