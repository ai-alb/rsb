//! Settings the user changes by hand (text size, contents panel width): kept in the database.

use std::time::Instant;

use crate::{App, SAVE_EVERY, SIZE_RANGE};

const SIZE: &str = "size";
const PANEL_WIDTH: &str = "panel_width";

/// The settings as last written, and when.
#[derive(Default)]
pub struct Stored {
    values: (f32, Option<f32>),
    at: Option<Instant>,
}

impl App {
    pub fn load_settings(&mut self) {
        let Some(db) = &self.db else { return };
        let number = |key| db.setting(key).map(|v| v.and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()));
        match number(SIZE).and_then(|size| Ok((size, number(PANEL_WIDTH)?))) {
            Ok((size, width)) => {
                if let Some(size) = size {
                    self.size = size.clamp(*SIZE_RANGE.start(), *SIZE_RANGE.end());
                }
                self.sidebar.width = width;
            }
            Err(e) => self.message = Some((format!("Cannot read the settings: {e}"), Instant::now())),
        }
        self.stored.values = (self.size, self.sidebar.width);
    }

    /// Writes the settings if one changed.
    pub fn save_settings(&mut self) {
        let now = (self.size, self.sidebar.width);
        if now == self.stored.values {
            return;
        }
        let Some(db) = &self.db else { return };
        let mut done = db.set_setting(SIZE, &now.0.to_string());
        if let Some(width) = now.1 {
            done = done.and_then(|()| db.set_setting(PANEL_WIDTH, &width.to_string()));
        }
        if let Err(e) = done {
            self.message = Some((format!("Cannot save the settings: {e}"), Instant::now()));
        }
        self.stored = Stored { values: now, at: Some(Instant::now()) };
    }

    /// Once per frame: a change is written at most every `SAVE_EVERY` (zooming and dragging change it often).
    pub fn keep_settings(&mut self, ctx: &eframe::egui::Context) {
        if (self.size, self.sidebar.width) == self.stored.values {
            return;
        }
        let wait = self.stored.at.map_or(std::time::Duration::ZERO, |t| SAVE_EVERY.saturating_sub(t.elapsed()));
        if wait.is_zero() {
            self.save_settings();
        } else {
            ctx.request_repaint_after(wait);
        }
    }
}
